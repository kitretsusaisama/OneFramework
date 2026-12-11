//! Activation: the single publication operation (ADR 0028 §5, §6).
//!
//! [`Activator`] is the only path from a wanted generation to a serving one. It
//! owns the control-side decisions — epoch, approval, journal — and reaches the
//! serving side through exactly one edge: [`SnapshotCell::publish`], the
//! compare-and-set swap. It never mutates a route table, a registry or a graph
//! (`harness-tester/ARCHITECTURE-CONTRACT.md` §2 forbids `control plane ->
//! direct mutation of in-process route/module/policy registries`), so there is
//! no way to half-apply a candidate.
//!
//! The journal is written around the swap so every crash boundary has a defined
//! recovery, and refusal always leaves the active generation alone (`RUN-001`,
//! `RUN-003`, `RUN-004`).

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use eghil_runtime_data_plane::{
    Generation, PublishError, RetiredGeneration, RuntimeSnapshot, SnapshotCell, SnapshotHash,
};

use crate::candidate::{Candidate, CandidateError, ControlEpoch};
use crate::journal::{Journal, JournalError, JournalEvent};
use crate::rollout::{CandidateDigest, RolloutState, RolloutStatus, SnapshotDigest};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivationError {
    /// The candidate is not publishable on its own terms.
    Candidate(CandidateError),
    /// A lower control epoch: refused even when the generation advances.
    Epoch {
        durable: ControlEpoch,
        desired: ControlEpoch,
    },
    /// Boot cannot invent a higher fencing epoch that is absent from the local
    /// durable journal. An operator must boot at the durable epoch and raise it
    /// through the journaled control operation.
    EpochNotDurable {
        durable: ControlEpoch,
        requested: ControlEpoch,
    },
    /// A high-risk candidate with no recorded approval.
    Unapproved {
        generation: Generation,
    },
    /// The data plane refused the swap; active state is unchanged.
    Publish(PublishError),
    Journal(JournalError),
    /// Boot was handed a generation the journal cannot account for. Refusing is
    /// the whole point: the alternative is serving a set nothing attests to.
    BootMismatch {
        expected: Generation,
        found: Generation,
    },
    /// Readiness acknowledged while no activation is awaiting it.
    NotActivating(String),
    /// A delayed health result is for a different activation than the one active.
    StaleReadiness {
        expected: Generation,
        active: Generation,
    },
    /// The serving plane's immutable generation UUID is not derived from the
    /// active control snapshot digest.
    #[cfg(feature = "legacy-serving-bridge")]
    ServingIdentity {
        expected: kernel::identity::GenerationId,
        found: kernel::identity::GenerationId,
    },
    /// A new activation cannot replace a generation whose readiness is unresolved.
    ReadinessPending {
        generation: Generation,
    },
    /// A prior activation has an uncertain commit/journal outcome; reconciliation is mandatory.
    Uncertain,
    /// The control epoch counter cannot advance without wrapping.
    EpochExhausted,
}

impl fmt::Display for ActivationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ActivationError::Candidate(error) => write!(f, "candidate refused: {error}"),
            ActivationError::Epoch { durable, desired } => write!(
                f,
                "candidate epoch {desired} is below the durable control epoch {durable}"
            ),
            ActivationError::EpochNotDurable { durable, requested } => write!(
                f,
                "requested boot epoch {requested} is ahead of the local durable control epoch {durable}; boot at the durable epoch and raise it through the journaled control operation"
            ),
            ActivationError::Unapproved { generation } => write!(
                f,
                "high-risk candidate generation {generation} carries no approval"
            ),
            ActivationError::Publish(error) => write!(f, "publication refused: {error}"),
            ActivationError::Journal(error) => write!(f, "{error}"),
            ActivationError::BootMismatch { expected, found } => write!(
                f,
                "the activation journal expects generation {expected} but boot produced {found}: \
                 rebuild the runtime inputs, or clear \
                 storage/framework/activation-journal.jsonl under an explicit operator decision"
            ),
            ActivationError::NotActivating(state) => {
                write!(f, "no activation awaits acknowledgement (state {state})")
            }
            ActivationError::StaleReadiness { expected, active } => write!(
                f,
                "readiness result belongs to generation {expected}, but generation {active} is active"
            ),
            #[cfg(feature = "legacy-serving-bridge")]
            ActivationError::ServingIdentity { expected, found } => write!(
                f,
                "serving generation identity {found} does not match the content-derived control identity {expected}"
            ),
            ActivationError::ReadinessPending { generation } => write!(
                f,
                "generation {generation} is awaiting readiness; acknowledge or reconcile it before starting another activation"
            ),
            ActivationError::Uncertain => write!(
                f,
                "activation state is uncertain; reconcile the durable journal and active snapshot before another mutation"
            ),
            ActivationError::EpochExhausted => write!(f, "control epoch counter exhausted; refusing wraparound"),
        }
    }
}

impl std::error::Error for ActivationError {}

impl From<CandidateError> for ActivationError {
    fn from(error: CandidateError) -> Self {
        ActivationError::Candidate(error)
    }
}

impl From<PublishError> for ActivationError {
    fn from(error: PublishError) -> Self {
        ActivationError::Publish(error)
    }
}

impl From<JournalError> for ActivationError {
    fn from(error: JournalError) -> Self {
        ActivationError::Journal(error)
    }
}

/// The control plane of one serving process.
pub struct Activator {
    cell: SnapshotCell,
    journal: Journal,
    epoch: ControlEpoch,
    /// Previous in-memory epoch when an EpochRaised append returned an uncertain
    /// outcome. Reconciliation keeps the new value only if the journal contains it.
    uncertain_epoch_previous: Option<ControlEpoch>,
    desired: Option<CandidateDigest>,
    /// Exact activation identity for which readiness is currently being checked.
    /// Kept separate from `desired` because a cold-boot generation is active and
    /// awaiting readiness even though no rollout request has been made.
    readiness_target: Option<CandidateDigest>,
    state: RolloutState,
    high_risk_deadline_ms: Option<u64>,
    process_instance_id: String,
}

impl fmt::Debug for Activator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Activator")
            .field("generation", &self.cell.generation())
            .field("epoch", &self.epoch)
            .field("state", &self.state)
            .field("desired", &self.desired)
            .field("journal", &self.journal.path())
            .finish()
    }
}

impl Activator {
    /// Reconcile the journal and start serving `first`.
    ///
    /// `process_instance_id` comes from the host: this crate deliberately does
    /// not mint a second per-process identity while the host status surface
    /// still carries its own (ADR 0028 §9).
    pub fn boot(
        root: &Path,
        first: Arc<RuntimeSnapshot>,
        epoch: ControlEpoch,
        process_instance_id: impl Into<String>,
    ) -> Result<Self, ActivationError> {
        first
            .validate()
            .map_err(|error| ActivationError::Candidate(error.into()))?;
        let journal = Journal::under(root);
        let log = journal.read()?;

        if let Some(durable_epoch) = log.durable_epoch() {
            if epoch < durable_epoch {
                return Err(ActivationError::Epoch {
                    durable: durable_epoch,
                    desired: epoch,
                });
            }
            if epoch > durable_epoch {
                // Do not accept an in-memory fencing floor the journal cannot
                // reproduce after restart. Cross-host epoch authorities need a
                // transactional shared store; this file-backed mode fails closed.
                return Err(ActivationError::EpochNotDurable {
                    durable: durable_epoch,
                    requested: epoch,
                });
            }
        }

        let cell = SnapshotCell::new(Arc::clone(&first))?;
        let expected = log.expected().cloned();
        let pending = log.unresolved_prepared()?.is_some();
        let mut this = Self {
            cell,
            journal,
            epoch,
            uncertain_epoch_previous: None,
            desired: None,
            readiness_target: None,
            state: if pending {
                RolloutState::Uncertain
            } else {
                RolloutState::Idle
            },
            high_risk_deadline_ms: None,
            process_instance_id: process_instance_id.into(),
        };

        if pending {
            // A swap may have happened immediately before the process died and
            // before its Activated acknowledgement. Resolve it against the
            // exact generation and digest before admitting new work.
            this.reconcile()?;
        } else if let Some(record) = expected {
            if record.generation != first.generation || record.hash != first.hash().as_hex() {
                return Err(ActivationError::BootMismatch {
                    expected: record.generation,
                    found: first.generation,
                });
            }
            let activation = CandidateDigest {
                generation: first.generation,
                hash: first.hash(),
                epoch: record.epoch,
            };
            this.desired = Some(activation.clone());
            this.readiness_target = if log.acknowledges(&record) {
                None
            } else {
                Some(activation)
            };
            this.state = if log.acknowledges(&record) {
                RolloutState::Converged
            } else {
                RolloutState::Activating
            };
        } else {
            // A cold boot is itself an activation: record it so the next boot
            // has something to reconcile against, and stay non-converged until
            // readiness says otherwise (G4).
            let active = this.cell.pin();
            let hash = active.hash();
            this.record(JournalEvent::Activated, this.cell.generation(), &hash)?;
            this.readiness_target = Some(CandidateDigest {
                generation: active.generation,
                hash,
                epoch: this.epoch,
            });
            this.state = RolloutState::Activating;
        }
        Ok(this)
    }

    /// Publish a candidate: epoch and approval gates, `prepared` on disk, then
    /// one compare-and-set swap, then `activated`. A refusal at any gate leaves
    /// the active generation exactly as it was and writes only evidence.
    pub fn activate(&mut self, candidate: &Candidate) -> Result<Generation, ActivationError> {
        if self.state == RolloutState::Uncertain {
            return Err(ActivationError::Uncertain);
        }
        if self.state == RolloutState::Activating {
            return Err(ActivationError::ReadinessPending {
                generation: self.cell.generation(),
            });
        }
        if self.state == RolloutState::Prepared {
            return Err(ActivationError::Uncertain);
        }
        let digest = CandidateDigest::of(candidate);
        if candidate.epoch < self.epoch {
            self.reject(&digest)?;
            return Err(ActivationError::Epoch {
                durable: self.epoch,
                desired: candidate.epoch,
            });
        }
        if !candidate.is_approved() {
            self.reject(&digest)?;
            return Err(ActivationError::Unapproved {
                generation: digest.generation,
            });
        }

        // A candidate from a newer control epoch advances this process's
        // durable fencing floor before its Prepared record. Otherwise the
        // Activated record and readiness token could carry different epochs,
        // making recovery treat a valid acknowledgement as stale.
        if candidate.epoch > self.epoch {
            let previous_epoch = self.epoch;
            self.epoch = candidate.epoch;
            let active = self.cell.pin();
            if let Err(error) =
                self.record(JournalEvent::EpochRaised, active.generation, &active.hash())
            {
                self.uncertain_epoch_previous = Some(previous_epoch);
                self.state = RolloutState::Uncertain;
                return Err(ActivationError::Journal(error));
            }
            self.uncertain_epoch_previous = None;
        }

        // RUN-001/RUN-003/RUN-004 say a refusal leaves the active generation
        // exactly as it was *and writes only evidence*. The stale check has to
        // happen here, before the durable `Prepared` intent, because
        // `SnapshotCell::publish` is the only other place that refuses a
        // candidate and by then the intent is already on disk. A stale or
        // duplicate generation would leave a `prepared` line that no
        // `activated` line can ever consume: the journal validator refuses to
        // replay it (`journal.rs` "prepared generation sequence must exceed the
        // active generation"), so the Activator is poisoned for every later
        // activation — the durable record of a rejected request becomes the
        // reason the next legal request fails.
        let active_generation = self.cell.generation();
        if digest.generation <= active_generation {
            self.reject(&digest)?;
            return Err(ActivationError::Publish(PublishError::Stale {
                active: active_generation,
                desired: digest.generation,
            }));
        }

        self.desired = Some(digest.clone());
        self.state = RolloutState::Prepared;
        if let Err(error) = self.record(JournalEvent::Prepared, digest.generation, &digest.hash) {
            // A partial write may or may not have reached durable storage. Do
            // not reuse this Activator until it has reconciled the file and the
            // live pointer.
            self.state = RolloutState::Uncertain;
            return Err(ActivationError::Journal(error));
        }

        match self.cell.publish(Arc::new(candidate.snapshot.clone())) {
            Ok(generation) => {
                if let Err(error) = self.record(JournalEvent::Activated, generation, &digest.hash) {
                    self.state = RolloutState::Uncertain;
                    return Err(ActivationError::Journal(error));
                }
                self.high_risk_deadline_ms = candidate.policy_deadline_ms;
                self.readiness_target = Some(digest);
                self.state = RolloutState::Activating;
                Ok(generation)
            }
            Err(error) => {
                self.reject(&digest)?;
                Err(ActivationError::Publish(error))
            }
        }
    }

    /// Return the exact identity that asynchronous readiness work must capture
    /// before it starts. A callback must pass this token back; querying it only
    /// after a callback completes defeats stale-result protection.
    pub fn readiness_token(&self) -> Result<CandidateDigest, ActivationError> {
        if self.state != RolloutState::Activating {
            return Err(ActivationError::NotActivating(format!("{:?}", self.state)));
        }
        self.readiness_target.clone().ok_or_else(|| {
            ActivationError::NotActivating("activating state has no readiness target".to_string())
        })
    }

    /// Acknowledge readiness only for the exact activation identity captured
    /// when health checks began. Generation, content hash and control epoch all
    /// participate, so a delayed callback cannot converge a later rollout.
    pub fn mark_converged(&mut self, token: &CandidateDigest) -> Result<(), ActivationError> {
        if self.state != RolloutState::Activating {
            return Err(ActivationError::NotActivating(format!("{:?}", self.state)));
        }
        let active = self.cell.pin();
        let expected = self.readiness_target.as_ref().ok_or_else(|| {
            ActivationError::NotActivating("activating state has no readiness target".to_string())
        })?;
        if token != expected || token.generation != active.generation || token.hash != active.hash()
        {
            return Err(ActivationError::StaleReadiness {
                expected: token.generation,
                active: active.generation,
            });
        }
        if let Err(error) = self.journal.append(&crate::journal::JournalRecord::new(
            JournalEvent::Converged,
            token.epoch,
            active.generation,
            &active.hash(),
        )) {
            self.state = RolloutState::Uncertain;
            return Err(ActivationError::Journal(error));
        }
        self.desired = Some(token.clone());
        self.readiness_target = None;
        self.state = RolloutState::Converged;
        Ok(())
    }

    /// Raise the control epoch, durably. Every candidate prepared below the new
    /// epoch is then refused, which is how an operator freezes a rollout without
    /// touching serving state (`RUN-003`).
    pub fn bump_epoch(&mut self) -> Result<ControlEpoch, ActivationError> {
        match self.state {
            RolloutState::Activating => {
                return Err(ActivationError::ReadinessPending {
                    generation: self.cell.generation(),
                });
            }
            RolloutState::Prepared | RolloutState::Uncertain => {
                return Err(ActivationError::Uncertain);
            }
            RolloutState::Idle | RolloutState::Converged | RolloutState::Rejected => {}
        }
        let previous_epoch = self.epoch;
        self.epoch = self
            .epoch
            .checked_next()
            .ok_or(ActivationError::EpochExhausted)?;
        let active = self.cell.pin();
        if let Err(error) =
            self.record(JournalEvent::EpochRaised, active.generation, &active.hash())
        {
            // The append may have failed before or after the newline reached
            // durable storage. Keep the old value so reconcile can decide from
            // the committed journal prefix rather than trusting RAM.
            self.uncertain_epoch_previous = Some(previous_epoch);
            self.state = RolloutState::Uncertain;
            return Err(ActivationError::Journal(error));
        }
        self.uncertain_epoch_previous = None;
        Ok(self.epoch)
    }

    /// The pin-once-at-entry acquisition (root ADR 0015 §2).
    pub fn pin(&self) -> Arc<RuntimeSnapshot> {
        self.cell.pin()
    }

    pub fn generation(&self) -> Generation {
        self.cell.generation()
    }

    pub fn epoch(&self) -> ControlEpoch {
        self.epoch
    }

    pub fn state(&self) -> RolloutState {
        self.state
    }

    pub fn retained(&self) -> Vec<RetiredGeneration> {
        self.cell.retained()
    }

    /// Borrow the underlying [`SnapshotCell`] (for `pin_guard` / `prune_drained`).
    pub fn cell(&self) -> &SnapshotCell {
        &self.cell
    }

    /// What this process reports (G4): desired and active digests, separately.
    pub fn status(&self) -> RolloutStatus {
        let active = self.cell.pin();
        RolloutStatus {
            process_instance_id: self.process_instance_id.clone(),
            desired: self.desired.clone(),
            active: SnapshotDigest::of(&active),
            epoch: self.epoch,
            state: self.state,
            high_risk_deadline_ms: self.high_risk_deadline_ms,
        }
    }

    fn reject(&mut self, digest: &CandidateDigest) -> Result<(), ActivationError> {
        // Rejection is evidence about the attempted candidate, so preserve its
        // submitted epoch rather than recording the incumbent's current epoch.
        // JournalLog::durable_epoch intentionally ignores Rejected records: an
        // unapproved or stale request must never raise the fencing floor.
        if let Err(error) = self.journal.append(&crate::journal::JournalRecord::new(
            JournalEvent::Rejected,
            digest.epoch,
            digest.generation,
            &digest.hash,
        )) {
            self.state = RolloutState::Uncertain;
            return Err(ActivationError::Journal(error));
        }
        self.desired = None;
        self.state = RolloutState::Rejected;
        Ok(())
    }

    /// Reconcile an uncertain in-process operation against the committed journal
    /// prefix and current serving pointer. A prepared candidate is acknowledged
    /// only when the live generation AND digest match it exactly. Otherwise it
    /// is rejected only when the previous activated record still matches the
    /// live pointer. Any third state fails closed.
    pub fn reconcile(&mut self) -> Result<(), ActivationError> {
        let log = self.journal.read()?;
        let durable_epoch = log.durable_epoch();
        if let Some(previous_epoch) = self.uncertain_epoch_previous {
            // If the increment is present in the committed journal, preserve it
            // (the original append may have reported a post-write sync error).
            // Otherwise roll RAM back to the pre-attempt value. A torn tail is
            // deliberately excluded by Journal::read and will be repaired by
            // the next append.
            if !durable_epoch.is_some_and(|durable| durable >= self.epoch) {
                self.epoch = previous_epoch;
            }
            self.uncertain_epoch_previous = None;
        }
        if let Some(durable_epoch) = durable_epoch {
            if self.epoch < durable_epoch {
                return Err(ActivationError::Epoch {
                    durable: durable_epoch,
                    desired: self.epoch,
                });
            }
        }
        let active = self.cell.pin();
        let active_hash = active.hash().as_hex().to_string();

        let unresolved_prepared = log.unresolved_prepared()?;

        if let Some(prepared) = unresolved_prepared {
            if prepared.generation == active.generation && prepared.hash == active_hash {
                self.journal.append(&crate::journal::JournalRecord::new(
                    JournalEvent::Activated,
                    prepared.epoch,
                    active.generation,
                    &active.hash(),
                ))?;
                let activation = CandidateDigest {
                    generation: active.generation,
                    hash: active.hash(),
                    epoch: prepared.epoch,
                };
                self.desired = Some(activation.clone());
                self.readiness_target = Some(activation);
                self.state = RolloutState::Activating;
                return Ok(());
            }
            let expected = log.expected().ok_or(ActivationError::BootMismatch {
                expected: prepared.generation,
                found: active.generation,
            })?;
            if expected.generation == active.generation && expected.hash == active_hash {
                self.journal.append(&crate::journal::JournalRecord::new(
                    JournalEvent::Rejected,
                    prepared.epoch,
                    prepared.generation,
                    &SnapshotHash::parse(&prepared.hash).map_err(|error| {
                        ActivationError::Journal(JournalError::Corrupt {
                            line: 0,
                            detail: error.to_string(),
                        })
                    })?,
                ))?;
                // The candidate did not become active. Restore the readiness
                // state of the generation that remained live instead of leaving
                // the bridge in a synthetic Rejected state that cannot safely
                // distinguish an already-ready incumbent from an unready one.
                let incumbent = CandidateDigest {
                    generation: active.generation,
                    hash: active.hash(),
                    epoch: expected.epoch,
                };
                self.desired = Some(incumbent.clone());
                if log.acknowledges(expected) {
                    self.readiness_target = None;
                    self.state = RolloutState::Converged;
                } else {
                    self.readiness_target = Some(incumbent);
                    self.state = RolloutState::Activating;
                }
                return Ok(());
            }
            return Err(ActivationError::BootMismatch {
                expected: prepared.generation,
                found: active.generation,
            });
        }

        if let Some(expected) = log.expected() {
            if expected.generation != active.generation || expected.hash != active_hash {
                return Err(ActivationError::BootMismatch {
                    expected: expected.generation,
                    found: active.generation,
                });
            }
            let activation = CandidateDigest {
                generation: active.generation,
                hash: active.hash(),
                epoch: expected.epoch,
            };
            self.desired = Some(activation.clone());
            let converged = log.acknowledges(expected);
            self.readiness_target = if converged { None } else { Some(activation) };
            self.state = if converged {
                RolloutState::Converged
            } else {
                RolloutState::Activating
            };
            return Ok(());
        }

        self.desired = None;
        self.readiness_target = None;
        self.state = RolloutState::Idle;
        Ok(())
    }

    fn record(
        &self,
        event: JournalEvent,
        generation: Generation,
        hash: &SnapshotHash,
    ) -> Result<(), JournalError> {
        self.journal.append(&crate::journal::JournalRecord::new(
            event, self.epoch, generation, hash,
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use eghil_foundation::{AuthorizationRevision, FeatureRevision};
    use eghil_runtime_data_plane::{ConfigRevision, ModulePins, RouteRevision};

    use crate::candidate::{RiskLevel, ValidationReport};

    use super::*;

    fn snapshot(generation: u64) -> RuntimeSnapshot {
        RuntimeSnapshot::new(
            Generation::new(generation),
            RouteRevision {
                manifests_hash: format!("{:0>2x}", generation).repeat(32),
                artifact_digest: "b".repeat(64),
            },
            ConfigRevision {
                version: generation,
                hash: "c".repeat(64),
            },
            FeatureRevision(generation),
            AuthorizationRevision(generation),
            ModulePins::default(),
        )
    }

    fn candidate(generation: u64, epoch: ControlEpoch) -> Candidate {
        Candidate::prepare(
            snapshot(generation),
            epoch,
            RiskLevel::Standard,
            ValidationReport::all_passing(),
            None,
        )
        .expect("prepared")
    }

    /// A scratch root, removed before use so a previous run's journal cannot
    /// masquerade as this run's evidence.
    fn root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kelson-activator-{name}"));
        std::fs::remove_dir_all(&dir).ok();
        dir
    }

    fn boot(dir: &Path, generation: u64, epoch: ControlEpoch) -> Activator {
        Activator::boot(
            dir,
            Arc::new(snapshot(generation)),
            epoch,
            format!("proc-{generation}"),
        )
        .expect("boot")
    }

    #[test]
    fn boot_refuses_an_epoch_ahead_of_the_local_durable_journal() {
        let dir = root("boot-epoch-ahead-of-journal");
        let mut first = boot(&dir, 1, ControlEpoch::FIRST);
        let token = first.readiness_token().expect("boot readiness token");
        first.mark_converged(&token).expect("boot ready");
        drop(first);

        let error = Activator::boot(
            &dir,
            Arc::new(snapshot(1)),
            ControlEpoch::new(2),
            "proc-ahead",
        )
        .expect_err("a process-local journal cannot accept an unrecorded higher epoch");
        assert!(matches!(
            error,
            ActivationError::EpochNotDurable {
                durable: ControlEpoch::FIRST,
                requested,
            } if requested == ControlEpoch::new(2)
        ));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn boot_records_its_generation_and_reports_both_digests() {
        let dir = root("cold-boot");
        let activator = boot(&dir, 1, ControlEpoch::FIRST);
        assert_eq!(activator.generation(), Generation::FIRST);
        assert_eq!(activator.state(), RolloutState::Activating);

        let status = activator.status();
        assert_eq!(status.active.generation, Generation::FIRST);
        assert!(
            status.desired.is_none(),
            "nothing was asked for beyond boot"
        );
        assert_eq!(status.process_instance_id, "proc-1");
        assert_eq!(status.epoch, ControlEpoch::FIRST);

        let log = Journal::under(&dir).read().expect("journal");
        assert_eq!(log.records.len(), 1);
        assert_eq!(log.records[0].event, JournalEvent::Activated);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rejecting_unpublished_prepared_candidate_restores_incumbent_readiness() {
        let dir = root("prepared-rejected-incumbent-ready");
        let mut activator = boot(&dir, 1, ControlEpoch::FIRST);
        let boot_token = activator.readiness_token().expect("boot token");
        activator.mark_converged(&boot_token).expect("boot ready");

        // Simulate the durable Prepared record reaching disk before the process
        // crashes, while the SnapshotCell still points to the incumbent.
        let attempted = candidate(2, ControlEpoch::FIRST);
        let digest = CandidateDigest::of(&attempted);
        activator
            .journal
            .append(&crate::journal::JournalRecord::new(
                JournalEvent::Prepared,
                attempted.epoch,
                digest.generation,
                &digest.hash,
            ))
            .expect("prepared intent");
        activator.state = RolloutState::Uncertain;
        drop(activator);

        let mut restarted = boot(&dir, 1, ControlEpoch::FIRST);
        assert_eq!(restarted.state(), RolloutState::Converged);
        restarted
            .reconcile()
            .expect("unpublished intent rejected and incumbent reconciled");
        assert_eq!(restarted.state(), RolloutState::Converged);
        assert_eq!(restarted.generation().value(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn restart_reconciles_and_a_foreign_generation_refuses_boot() {
        let dir = root("reconcile");
        let mut activator = boot(&dir, 1, ControlEpoch::FIRST);
        let boot_readiness = activator.readiness_token().expect("boot readiness");
        activator
            .mark_converged(&boot_readiness)
            .expect("boot ready");
        activator
            .activate(&candidate(2, ControlEpoch::FIRST))
            .expect("activated");
        let readiness = activator.readiness_token().expect("readiness token");
        activator.mark_converged(&readiness).expect("converged");
        drop(activator);

        // Restart on the same inputs: the journal expects generation 2 and the
        // converged record makes the state survivable.
        //
        // The count is asserted against the journal rather than hard-coded,
        // because the claim under test is "a reconciled boot writes nothing
        // new", not "a full activation cycle costs four lines". A cold boot,
        // its convergence, the prepared/activated pair and its convergence
        // are five records; writing a literal here made a correct boot look
        // like a regression the moment the cycle was counted honestly.
        let before_restart = Journal::under(&dir).read().expect("journal").records.len();
        assert_eq!(
            before_restart, 5,
            "cold boot + convergence + prepared/activated pair + convergence"
        );
        let restarted = boot(&dir, 2, ControlEpoch::FIRST);
        assert_eq!(restarted.state(), RolloutState::Converged);
        assert_eq!(
            Journal::under(&dir).read().expect("journal").records.len(),
            before_restart,
            "reconciled boot writes nothing new"
        );

        // A boot generation the journal cannot account for is refused outright.
        let error = Activator::boot(&dir, Arc::new(snapshot(3)), ControlEpoch::FIRST, "proc-x")
            .expect_err("a mismatched generation must refuse boot");
        assert_eq!(
            error,
            ActivationError::BootMismatch {
                expected: Generation::new(2),
                found: Generation::new(3),
            }
        );
        assert!(error.to_string().contains("activation-journal.jsonl"));

        // So is a corrupted journal: no partial trust.
        std::fs::write(
            Journal::under(&dir).path(),
            "{\"schema\":\"keel.activation-journal/1\",\"event\":\"activated\",\"epoch\":1,\"generation\":2,\"hash\":\"short\"}\n",
        )
        .expect("corrupt write");
        assert!(matches!(
            Activator::boot(&dir, Arc::new(snapshot(2)), ControlEpoch::FIRST, "proc-x"),
            Err(ActivationError::Journal(JournalError::Corrupt { .. }))
        ));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_uncommitted_intent_is_never_published_by_a_restart() {
        let dir = root("prepared-crash");
        let mut activator = boot(&dir, 1, ControlEpoch::FIRST);
        let boot_token = activator.readiness_token().expect("boot readiness token");
        activator
            .mark_converged(&boot_token)
            .expect("boot ready before preparing next candidate");
        // Land the process on a crash exactly between `prepared` and publication
        // by writing the intent, then dropping the process without a swap.
        let pending = candidate(2, ControlEpoch::FIRST);
        let digest = CandidateDigest::of(&pending);
        activator
            .record(JournalEvent::Prepared, digest.generation, &digest.hash)
            .expect("prepared record");
        drop(activator);

        let restarted = boot(&dir, 1, ControlEpoch::FIRST);
        assert_eq!(
            restarted.generation(),
            Generation::FIRST,
            "a prepared candidate is intent, never a published set (RUN-004)"
        );
        assert_eq!(restarted.state(), RolloutState::Converged);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_stale_generation_or_a_lower_epoch_leaves_active_untouched() {
        let dir = root("refusals");
        let mut activator = boot(&dir, 5, ControlEpoch::new(3));
        let boot_token = activator.readiness_token().expect("boot readiness");
        activator.mark_converged(&boot_token).expect("boot ready");

        for stale in [
            candidate(4, ControlEpoch::new(3)),
            candidate(5, ControlEpoch::new(3)),
        ] {
            let refused = activator
                .activate(&stale)
                .expect_err("a non-advancing generation is refused");
            assert!(
                matches!(
                    refused,
                    ActivationError::Publish(PublishError::Stale { .. })
                ),
                "{refused}"
            );
            assert_eq!(activator.generation(), Generation::new(5));
        }

        let lower_epoch = candidate(6, ControlEpoch::new(2));
        let refused = activator
            .activate(&lower_epoch)
            .expect_err("a lower control epoch is refused");
        assert_eq!(
            refused,
            ActivationError::Epoch {
                durable: ControlEpoch::new(3),
                desired: ControlEpoch::new(2),
            }
        );
        assert_eq!(activator.generation(), Generation::new(5));
        assert_eq!(activator.state(), RolloutState::Rejected);
        assert!(activator.status().desired.is_none());

        // The refusals are evidence in the journal, and the journal still
        // expects the generation that is actually serving.
        let log = Journal::under(&dir).read().expect("journal");
        assert_eq!(
            log.records
                .iter()
                .filter(|record| record.event == JournalEvent::Rejected)
                .count(),
            3
        );
        assert_eq!(
            log.expected().expect("expected").generation,
            Generation::new(5)
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rejected_future_epoch_is_audited_without_advancing_durable_epoch() {
        let dir = root("rejected-candidate-epoch-audit");
        let mut activator = boot(&dir, 1, ControlEpoch::FIRST);
        let boot_token = activator.readiness_token().expect("boot readiness token");
        activator.mark_converged(&boot_token).expect("boot ready");

        let unapproved = Candidate::prepare(
            snapshot(2),
            ControlEpoch::new(99),
            RiskLevel::High,
            ValidationReport::all_passing(),
            Some(1_000),
        )
        .expect("prepared high-risk candidate");
        let error = activator
            .activate(&unapproved)
            .expect_err("high-risk candidate must be approved");
        assert!(matches!(error, ActivationError::Unapproved { .. }));

        let log = activator.journal.read().expect("read rejection evidence");
        let rejected = log.records.last().expect("rejection record");
        assert_eq!(rejected.event, JournalEvent::Rejected);
        assert_eq!(rejected.epoch, ControlEpoch::new(99));
        assert_eq!(log.durable_epoch(), Some(ControlEpoch::FIRST));
        assert_eq!(activator.epoch(), ControlEpoch::FIRST);
        assert_eq!(activator.generation(), Generation::new(1));
    }

    #[test]
    fn epoch_raise_is_refused_while_active_generation_readiness_is_pending() {
        let dir = root("epoch-raise-readiness-pending");
        let mut activator = boot(&dir, 1, ControlEpoch::FIRST);
        assert_eq!(activator.state(), RolloutState::Activating);
        assert!(matches!(
            activator.bump_epoch(),
            Err(ActivationError::ReadinessPending { generation }) if generation == Generation::FIRST
        ));
        assert_eq!(activator.epoch(), ControlEpoch::FIRST);

        let token = activator.readiness_token().expect("boot readiness token");
        activator
            .mark_converged(&token)
            .expect("boot readiness passes");
        assert_eq!(
            activator
                .bump_epoch()
                .expect("epoch can advance after readiness"),
            ControlEpoch::new(2)
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_epoch_raise_freezes_older_candidates_durably() {
        let dir = root("epoch-raise");
        let mut activator = boot(&dir, 1, ControlEpoch::FIRST);
        let boot_token = activator.readiness_token().expect("boot readiness");
        activator.mark_converged(&boot_token).expect("boot ready");
        assert_eq!(
            activator.bump_epoch().expect("raised"),
            ControlEpoch::new(2)
        );
        assert!(matches!(
            activator.activate(&candidate(2, ControlEpoch::FIRST)),
            Err(ActivationError::Epoch { .. })
        ));
        assert_eq!(activator.generation(), Generation::FIRST);
        drop(activator);

        // The raise survives the restart: booting below it is refused.
        let frozen = Activator::boot(&dir, Arc::new(snapshot(1)), ControlEpoch::FIRST, "proc-old")
            .expect_err("a restart cannot lower the durable epoch");
        assert!(
            matches!(frozen, ActivationError::Epoch { durable, .. }
                if durable == ControlEpoch::new(2)),
            "{frozen}"
        );
        let restarted = boot(&dir, 1, ControlEpoch::new(2));
        assert_eq!(restarted.epoch(), ControlEpoch::new(2));
        assert_eq!(
            Journal::under(&dir)
                .read()
                .expect("journal")
                .expected()
                .expect("expected")
                .generation,
            Generation::FIRST,
            "an epoch raise never becomes a generation expectation"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_higher_epoch_candidate_advances_the_durable_floor_before_activation() {
        let dir = root("candidate-raises-epoch");
        let mut activator = boot(&dir, 1, ControlEpoch::FIRST);
        let boot_token = activator.readiness_token().expect("boot readiness");
        activator.mark_converged(&boot_token).expect("boot ready");

        activator
            .activate(&candidate(2, ControlEpoch::new(2)))
            .expect("higher epoch candidate accepted");
        assert_eq!(activator.epoch(), ControlEpoch::new(2));
        let readiness = activator.readiness_token().expect("candidate readiness");
        assert_eq!(readiness.epoch, ControlEpoch::new(2));
        let log = Journal::under(&dir).read().expect("journal");
        assert!(log.records.iter().any(|record| {
            record.event == JournalEvent::EpochRaised && record.epoch == ControlEpoch::new(2)
        }));
        assert_eq!(log.expected().unwrap().epoch, ControlEpoch::new(2));

        activator.mark_converged(&readiness).expect("readiness ack");
        drop(activator);
        let restarted = boot(&dir, 2, ControlEpoch::new(2));
        assert_eq!(restarted.state(), RolloutState::Converged);
        assert_eq!(restarted.epoch(), ControlEpoch::new(2));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_high_risk_candidate_needs_an_approval_before_it_publishes() {
        let dir = root("approval");
        let mut activator = boot(&dir, 1, ControlEpoch::FIRST);
        let boot_token = activator.readiness_token().expect("boot readiness");
        activator.mark_converged(&boot_token).expect("boot ready");
        let unapproved = Candidate::prepare(
            snapshot(2),
            ControlEpoch::FIRST,
            RiskLevel::High,
            ValidationReport::all_passing(),
            Some(1_000),
        )
        .expect("prepared");

        assert_eq!(
            activator
                .activate(&unapproved)
                .expect_err("unapproved high risk"),
            ActivationError::Unapproved {
                generation: Generation::new(2)
            }
        );
        assert_eq!(activator.generation(), Generation::FIRST);

        let approved = unapproved.with_approval("ops-lead");
        assert_eq!(
            activator.activate(&approved).expect("approved activates"),
            Generation::new(2)
        );
        assert_eq!(activator.status().high_risk_deadline_ms, Some(1_000));
        assert!(
            activator.status().fails_closed(1_000),
            "an expired high-risk policy fails closed even with the control plane unreachable"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_swap_is_the_only_publication_and_readiness_is_a_second_step() {
        let dir = root("two-steps");
        let mut activator = boot(&dir, 1, ControlEpoch::FIRST);
        assert_eq!(activator.state(), RolloutState::Activating);
        let boot_readiness = activator.readiness_token().expect("boot readiness token");
        activator
            .mark_converged(&boot_readiness)
            .expect("boot readiness");
        assert!(activator.status().is_converged());
        assert!(
            matches!(
                activator.mark_converged(&boot_readiness),
                Err(ActivationError::NotActivating(_))
            ),
            "a converged rollout is not acknowledged twice"
        );

        activator
            .activate(&candidate(2, ControlEpoch::FIRST))
            .expect("activated");
        let pinned = activator.pin();
        assert_eq!(pinned.generation, Generation::new(2));
        let status = activator.status();
        assert_eq!(status.state, RolloutState::Activating);
        assert!(
            !status.is_converged(),
            "the digest matches, but no readiness has been acknowledged yet"
        );
        assert_eq!(
            activator.retained().len(),
            1,
            "one generation retired by the swap"
        );

        let new_readiness = activator
            .readiness_token()
            .expect("new generation readiness token");
        assert!(
            matches!(
                activator.mark_converged(&boot_readiness),
                Err(ActivationError::StaleReadiness { .. })
            ),
            "a delayed readiness callback from the old generation must be rejected"
        );
        assert_eq!(activator.state(), RolloutState::Activating);
        activator
            .mark_converged(&new_readiness)
            .expect("acknowledged");
        let status = activator.status();
        assert!(status.is_converged() && status.desired_is_active());
        // A request pinned before the swap still runs its own generation.
        assert_eq!(pinned.generation, Generation::new(2));
        std::fs::remove_dir_all(&dir).ok();
    }
    #[test]
    fn a_convergence_record_from_another_epoch_does_not_mark_boot_converged() {
        let dir = root("stale-readiness-epoch");
        let first = boot(&dir, 1, ControlEpoch::FIRST);
        let active = first.pin();
        let wrong_epoch = crate::journal::JournalRecord::new(
            JournalEvent::Converged,
            ControlEpoch::new(2),
            active.generation,
            &active.hash(),
        );
        assert!(
            matches!(
                Journal::under(&dir).append(&wrong_epoch),
                Err(JournalError::Corrupt { .. })
            ),
            "a convergence acknowledgement cannot change the epoch of an activation"
        );
        drop(first);

        let restarted = boot(&dir, 1, ControlEpoch::FIRST);
        assert_eq!(restarted.state(), RolloutState::Activating);
        let token = restarted
            .readiness_token()
            .expect("readiness remains pending");
        assert_eq!(token.epoch, ControlEpoch::FIRST);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_new_activation_cannot_replace_a_generation_awaiting_readiness() {
        let dir = root("readiness-gates-next-activation");
        let mut activator = boot(&dir, 1, ControlEpoch::FIRST);
        let boot_token = activator.readiness_token().expect("boot token");
        let refused = activator
            .activate(&candidate(2, ControlEpoch::FIRST))
            .expect_err("must not replace an unacknowledged boot generation");
        assert!(
            matches!(refused, ActivationError::ReadinessPending { generation } if generation == Generation::FIRST)
        );
        assert_eq!(activator.generation(), Generation::FIRST);
        assert_eq!(
            activator.readiness_token().expect("same boot token"),
            boot_token
        );

        activator
            .mark_converged(&boot_token)
            .expect("boot is ready");
        activator
            .activate(&candidate(2, ControlEpoch::FIRST))
            .expect("second activation now allowed");
        let generation_two = activator.readiness_token().expect("generation two token");
        assert_eq!(generation_two.generation, Generation::new(2));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn reconciliation_acknowledges_prepared_candidate_only_when_live_digest_matches() {
        let dir = root("reconcile-prepared-published");
        let mut activator = boot(&dir, 1, ControlEpoch::FIRST);
        let boot_token = activator.readiness_token().expect("boot readiness token");
        activator.mark_converged(&boot_token).expect("boot ready");
        let candidate = candidate(2, ControlEpoch::FIRST);
        let digest = CandidateDigest::of(&candidate);
        Journal::under(&dir)
            .append(&crate::journal::JournalRecord::new(
                JournalEvent::Prepared,
                digest.epoch,
                digest.generation,
                &digest.hash,
            ))
            .expect("prepared intent");
        activator
            .cell
            .publish(Arc::new(candidate.snapshot.clone()))
            .expect("simulate serving swap before activated acknowledgement");
        activator.state = RolloutState::Uncertain;

        activator
            .reconcile()
            .expect("live candidate is acknowledged");
        assert_eq!(activator.generation(), Generation::new(2));
        assert_eq!(activator.state(), RolloutState::Activating);
        let log = Journal::under(&dir).read().expect("reconciled log");
        assert_eq!(log.expected().unwrap().generation, Generation::new(2));
        assert_eq!(log.records.last().unwrap().event, JournalEvent::Activated);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn reconciliation_rejects_unpublished_prepared_candidate_when_old_active_matches() {
        let dir = root("reconcile-prepared-unpublished");
        let mut activator = boot(&dir, 1, ControlEpoch::FIRST);
        let boot_token = activator.readiness_token().expect("boot readiness token");
        activator.mark_converged(&boot_token).expect("boot ready");
        let candidate = candidate(2, ControlEpoch::FIRST);
        let digest = CandidateDigest::of(&candidate);
        Journal::under(&dir)
            .append(&crate::journal::JournalRecord::new(
                JournalEvent::Prepared,
                digest.epoch,
                digest.generation,
                &digest.hash,
            ))
            .expect("prepared intent");
        activator.state = RolloutState::Uncertain;

        activator
            .reconcile()
            .expect("old active snapshot is still authoritative");
        assert_eq!(activator.generation(), Generation::FIRST);
        assert_eq!(activator.state(), RolloutState::Converged);
        let log = Journal::under(&dir).read().expect("reconciled log");
        assert_eq!(log.records.last().unwrap().event, JournalEvent::Rejected);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn epoch_reconciliation_reverts_an_uncommitted_in_memory_increment() {
        let dir = root("epoch-uncertain-not-committed");
        let mut activator = boot(&dir, 1, ControlEpoch::FIRST);
        let previous = activator.epoch();
        let attempted = previous.checked_next().expect("epoch available");
        activator.epoch = attempted;
        activator.uncertain_epoch_previous = Some(previous);
        activator.state = RolloutState::Uncertain;

        activator
            .reconcile()
            .expect("old journal state is authoritative");
        assert_eq!(activator.epoch(), previous);
        assert_eq!(activator.state(), RolloutState::Activating);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn epoch_reconciliation_keeps_an_increment_present_in_the_journal() {
        let dir = root("epoch-uncertain-committed");
        let mut activator = boot(&dir, 1, ControlEpoch::FIRST);
        let boot_token = activator.readiness_token().expect("boot readiness token");
        activator.mark_converged(&boot_token).expect("boot ready");
        let previous = activator.epoch();
        let attempted = previous.checked_next().expect("epoch available");
        let active = activator.pin();
        Journal::under(&dir)
            .append(&crate::journal::JournalRecord::new(
                JournalEvent::EpochRaised,
                attempted,
                active.generation,
                &active.hash(),
            ))
            .expect("simulate durable epoch record before acknowledgement loss");
        activator.epoch = attempted;
        activator.uncertain_epoch_previous = Some(previous);
        activator.state = RolloutState::Uncertain;

        activator
            .reconcile()
            .expect("durable epoch increment is authoritative");
        assert_eq!(activator.epoch(), attempted);
        assert_eq!(activator.state(), RolloutState::Converged);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn uncertain_activator_refuses_new_candidate_until_reconciled() {
        let dir = root("uncertain-blocks-next");
        let mut activator = boot(&dir, 1, ControlEpoch::FIRST);
        activator.state = RolloutState::Uncertain;
        let error = activator
            .activate(&candidate(2, ControlEpoch::FIRST))
            .expect_err("must not continue from an uncertain state");
        assert_eq!(error, ActivationError::Uncertain);
        assert_eq!(activator.generation(), Generation::FIRST);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn process_restart_recovers_published_candidate_with_missing_activated_ack() {
        let dir = root("restart-prepared-published");
        let mut _initial = boot(&dir, 1, ControlEpoch::FIRST);
        let boot_token = _initial.readiness_token().expect("boot readiness token");
        _initial.mark_converged(&boot_token).expect("boot ready");
        let candidate = candidate(2, ControlEpoch::FIRST);
        let digest = CandidateDigest::of(&candidate);
        Journal::under(&dir)
            .append(&crate::journal::JournalRecord::new(
                JournalEvent::Prepared,
                digest.epoch,
                digest.generation,
                &digest.hash,
            ))
            .expect("prepared intent durable");
        drop(_initial);

        // Restart is handed the snapshot that the prior process had already
        // swapped in, but whose Activated record was not acknowledged.
        let restarted = Activator::boot(
            &dir,
            Arc::new(candidate.snapshot),
            ControlEpoch::FIRST,
            "proc-restarted",
        )
        .expect("boot reconciles exact published candidate");
        assert_eq!(restarted.generation(), Generation::new(2));
        assert_eq!(restarted.state(), RolloutState::Activating);
        let log = Journal::under(&dir).read().expect("recovered journal");
        assert_eq!(log.expected().unwrap().generation, Generation::new(2));
        assert_eq!(log.records.last().unwrap().event, JournalEvent::Activated);
        std::fs::remove_dir_all(&dir).ok();
    }
}
