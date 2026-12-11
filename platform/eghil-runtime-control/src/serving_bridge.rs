//! Single-authority activation bridge (KDEF B4, ADR-0047 + ADR-0052 §3).
//!
//! The legacy [`Activator`] owns the control decisions — epoch, approval, journal
//! — and the digest projection (`SnapshotCell`). The canonical `runtime` serving
//! plane owns request execution through a pinned, resolved generation. Before this
//! bridge the two were disconnected: the Activator published a digest-only snapshot
//! that no request path read, while the serving plane was published by hand. This
//! adapter is the **one edge** between them, so there is a single publication
//! authority rather than two planes that can drift.
//!
//! Order is deliberate and fail-closed:
//! 1. Admission is frozen before either authority can move. Requests already
//!    admitted retain their immutable old-generation lease and may finish.
//! 2. Control validation, approval and durable journal intent run. A refusal
//!    leaves the active pointers unchanged and reopens admission; an uncertain
//!    journal outcome leaves admission frozen until reconciliation.
//! 3. The exact resolved generation and its executable handler bundle are
//!    published to the serving registry. Its serving UUID is derived from the
//!    control snapshot digest, so equal sequence numbers alone are insufficient.
//! 4. Admission remains sealed until readiness checks acknowledge the exact
//!    generation/hash/epoch token; publication is not synonymous with readiness.
//!
//! This is a serialized in-process bridge, not a shared atomic transaction:
//! the control snapshot, journal and serving registry are separate stores. A
//! process crash between their commits requires artifact-backed boot recovery;
//! the bridge deliberately refuses traffic when it cannot prove convergence.

//! Operational invariant: the bridge must be the **sole** publisher to the serving
//! plane it binds. The serving generation ID and activation-set digest are derived
//! from the control snapshot digest, but this does not yet attest the executable
//! handler bytes themselves or make the journal/control/serving stores one crash-atomic
//! transaction. Those remain production qualification blockers. New requests pin one
//! immutable handler bundle and behaviour snapshot while old requests drain on their
//! original leases.

use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

use eghil_runtime_data_plane::{Generation as DigestGeneration, RuntimeSnapshot, SnapshotHash};
use kernel::digest::ContentDigest;
use kernel::error::AppError;
use kernel::identity::GenerationId;
use runtime::generation::{Generation, ResolvedBehaviour};
use runtime::serving::{ServingActivation, ServingHandler};

use crate::activation::{ActivationError, Activator};
use crate::candidate::{Candidate, ControlEpoch};
use crate::rollout::{CandidateDigest, RolloutState, RolloutStatus};

/// A failure on the bridged activation path.
#[derive(Debug)]
pub enum BridgeError {
    /// The control plane refused the candidate. Active generation pointers are unchanged;
    /// ingress reopens only when the refusal is deterministic and the incumbent is safe.
    Activation(ActivationError),
    /// The serving plane refused the publication (e.g. a stale sequence). Surfaced,
    /// never swallowed: a divergence between the planes is an error, not a rounding.
    Serving(AppError),
    /// At boot or recovery the control and serving planes disagree on the active generation.
    /// Refusing is the point — the alternative is serving a set nothing attests to.
    Desynchronized { control: u64, serving: u64 },
    /// Control committed a generation but serving publication is still unresolved.
    /// The bridge retains the exact immutable generation for explicit reconciliation.
    PendingReconciliation { generation: u64 },
    /// Sequence numbers match, but the serving UUID is not derived from the control digest.
    GenerationIdentityMismatch {
        expected: GenerationId,
        serving: GenerationId,
    },
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BridgeError::Activation(error) => write!(f, "activation refused: {error}"),
            BridgeError::Serving(error) => write!(f, "serving publication refused: {error}"),
            BridgeError::Desynchronized { control, serving } => write!(
                f,
                "control plane is at generation {control} but the serving plane is at \
                 {serving}: reconcile the exact generation before admitting traffic"
            ),
            BridgeError::PendingReconciliation { generation } => write!(
                f,
                "generation {generation} has an unresolved serving publication; call reconcile before another activation"
            ),
            BridgeError::GenerationIdentityMismatch { expected, serving } => write!(
                f,
                "serving generation identity {serving} does not match control-derived identity {expected}"
            ),
        }
    }
}

impl std::error::Error for BridgeError {}

impl From<ActivationError> for BridgeError {
    fn from(error: ActivationError) -> Self {
        BridgeError::Activation(error)
    }
}

struct PendingServingPublication {
    generation: Generation,
    handlers: Option<HashMap<String, ServingHandler>>,
}

/// Domain-separate the control snapshot hash before deriving the serving
/// generation UUID. The UUID and activation-set digest then attest to the same
/// immutable snapshot identity across the two planes.
fn serving_content_digest(hash: &SnapshotHash) -> ContentDigest {
    ContentDigest::of_bytes(format!("kelson-serving-generation/v1:{}", hash.as_hex()).as_bytes())
}

/// Materialize a serving generation whose identity is bound to a control
/// snapshot. Hosts must use this constructor for boot generations; constructing
/// an unrelated `Generation::new(sequence, ...)` is intentionally rejected by
/// [`ServingBridge::boot`], even when the sequence numbers happen to match.
///
/// This binds the control-plane snapshot digest. Executable handler bytes still
/// require their own signed artifact digest and are not inferred from this value.
pub fn serving_generation_for_snapshot(
    snapshot: &RuntimeSnapshot,
    description: impl Into<String>,
    behaviour: ResolvedBehaviour,
) -> Generation {
    Generation::from_content_digest(
        snapshot.generation.value(),
        description,
        serving_content_digest(&snapshot.hash()),
    )
    .with_behaviour(behaviour)
}

/// The control plane of one serving process, bound to its canonical serving plane.
/// Control and serving pointers are separate process-local stores; a failed
/// second publication is retained as an explicit uncertain state and reconciled
/// by exact generation identity. This is not a cross-process atomic commit.
pub struct ServingBridge {
    activator: Activator,
    serving: Box<dyn ServingActivation>,
    pending: Option<PendingServingPublication>,
}

impl fmt::Debug for ServingBridge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServingBridge")
            .field("control_generation", &self.activator.generation().value())
            .field("serving_generation", &self.serving.current_generation())
            .field("epoch", &self.activator.epoch())
            .field(
                "pending_generation",
                &self
                    .pending
                    .as_ref()
                    .map(|pending| pending.generation.sequence),
            )
            .finish()
    }
}

impl ServingBridge {
    /// Boot the control plane and bind it to an already-initialized serving plane.
    ///
    /// The serving plane must already hold a generation whose sequence and
    /// content-derived UUID match the supplied control snapshot. The bridge
    /// refuses sequence or identity divergence; it also keeps ingress blocked
    /// until the active generation's readiness token is acknowledged. No second
    /// publication happens here, so exactly-once counting starts clean.
    pub fn boot(
        root: &Path,
        first: Arc<RuntimeSnapshot>,
        epoch: ControlEpoch,
        process_instance_id: impl Into<String>,
        serving: Box<dyn ServingActivation>,
    ) -> Result<Self, BridgeError> {
        // A caller may have started the HTTP listener before constructing this
        // bridge. Freeze ingress immediately; every boot failure leaves it frozen.
        serving.set_admission_blocked(true);
        let expected_hash = first.hash();
        let activator = Activator::boot(root, first, epoch, process_instance_id)?;
        let control = activator.generation().value();
        let serving_seq = serving.current_generation();
        if control != serving_seq {
            return Err(BridgeError::Desynchronized {
                control,
                serving: serving_seq,
            });
        }
        let expected_id = Generation::from_content_digest(
            control,
            "boot identity",
            serving_content_digest(&expected_hash),
        )
        .id;
        let serving_id = serving.current_generation_id();
        if expected_id != serving_id {
            return Err(BridgeError::GenerationIdentityMismatch {
                expected: expected_id,
                serving: serving_id,
            });
        }
        let bridge = Self {
            activator,
            serving,
            pending: None,
        };
        // Publication is not readiness. A generation that has not passed its
        // generation-bound health checks must not receive normal traffic.
        // Sequence equality is still not cryptographic content attestation; see
        // the module-level qualification blocker.
        if bridge.activator.state() == RolloutState::Converged {
            bridge.serving.set_admission_blocked(false);
        }
        Ok(bridge)
    }

    /// Activate a candidate: require the incumbent to be converged, freeze ingress,
    /// pass control gates, then publish serving state. Publication leaves ingress
    /// frozen until the generation-bound readiness token is acknowledged. If the
    /// serving publication fails after control committed, the exact generation is
    /// retained in `pending` and no further mutation is allowed until reconciliation.
    pub fn activate(
        &mut self,
        candidate: &Candidate,
        behaviour: ResolvedBehaviour,
    ) -> Result<u64, BridgeError> {
        self.activate_inner(candidate, behaviour, None)
    }

    /// Activate a candidate with a replacement executable handler bundle. This
    /// is the code/module evolution path; route/config-only updates may reuse the
    /// incumbent bundle through `activate`.
    pub fn activate_with_handlers(
        &mut self,
        candidate: &Candidate,
        behaviour: ResolvedBehaviour,
        handlers: HashMap<String, ServingHandler>,
    ) -> Result<u64, BridgeError> {
        self.activate_inner(candidate, behaviour, Some(handlers))
    }

    fn activate_inner(
        &mut self,
        candidate: &Candidate,
        behaviour: ResolvedBehaviour,
        handlers: Option<HashMap<String, ServingHandler>>,
    ) -> Result<u64, BridgeError> {
        if let Some(pending) = &self.pending {
            self.serving.set_admission_blocked(true);
            return Err(BridgeError::PendingReconciliation {
                generation: pending.generation.sequence,
            });
        }
        match self.activator.state() {
            RolloutState::Activating => {
                return Err(BridgeError::Activation(ActivationError::ReadinessPending {
                    generation: self.activator.generation(),
                }));
            }
            RolloutState::Uncertain | RolloutState::Prepared => {
                self.serving.set_admission_blocked(true);
                return Err(BridgeError::Activation(ActivationError::Uncertain));
            }
            RolloutState::Idle | RolloutState::Converged | RolloutState::Rejected => {}
        }

        // Freeze ingress before the control pointer can move. Requests already
        // admitted retain their old generation lease and may complete normally.
        self.serving.set_admission_blocked(true);
        let sequence = match self.activator.activate(candidate) {
            Ok(generation) => generation.value(),
            Err(error) => {
                // Activator may return a journal acknowledgement error after the
                // control SnapshotCell already swapped. Retain the serving work
                // only when the control pointer proves this exact candidate won.
                let active = self.activator.pin();
                if self.activator.state() == RolloutState::Uncertain {
                    if active.generation == candidate.generation()
                        && active.hash() == candidate.hash()
                    {
                        let generation = Generation::from_content_digest(
                            active.generation.value(),
                            format!(
                                "activation {} (journal reconciliation pending)",
                                active.generation
                            ),
                            serving_content_digest(&active.hash()),
                        )
                        .with_behaviour(behaviour);
                        self.pending = Some(PendingServingPublication {
                            generation,
                            handlers,
                        });
                    }
                    // Even when the candidate did not become active, an uncertain
                    // journal outcome must be reconciled before ingress resumes.
                    self.serving.set_admission_blocked(true);
                } else {
                    // A deterministic refusal leaves the previously active generation
                    // unchanged; only that non-uncertain path may reopen admission.
                    self.serving.set_admission_blocked(false);
                }
                return Err(BridgeError::Activation(error));
            }
        };

        let active = self.activator.pin();
        let generation = Generation::from_content_digest(
            sequence,
            format!("activation {sequence}"),
            serving_content_digest(&active.hash()),
        )
        .with_behaviour(behaviour);
        self.pending = Some(PendingServingPublication {
            generation,
            handlers,
        });
        self.reconcile_pending()
    }

    /// Reconcile an uncertain control journal acknowledgement and serving-plane
    /// publication. Success requires exact generation ID AND sequence equality.
    /// A merely equal sequence is insufficient because an ID collision/reuse or
    /// external publisher must never be mistaken for this candidate.
    pub fn reconcile(&mut self) -> Result<(), BridgeError> {
        if self.pending.is_some() {
            self.reconcile_pending().map(|_| ())
        } else {
            self.serving.set_admission_blocked(true);
            self.activator.reconcile()?;
            let control = self.activator.generation().value();
            let serving = self.serving.current_generation();
            if control != serving {
                return Err(BridgeError::Desynchronized { control, serving });
            }
            if self.activator.state() == RolloutState::Converged {
                self.serving.set_admission_blocked(false);
            } else {
                self.serving.set_admission_blocked(true);
            }
            Ok(())
        }
    }

    /// Supply a corrected executable bundle for a pending candidate whose route
    /// closure was incomplete, then retry exact publication reconciliation.
    pub fn reconcile_with_handlers(
        &mut self,
        handlers: HashMap<String, ServingHandler>,
    ) -> Result<u64, BridgeError> {
        let pending = self
            .pending
            .as_mut()
            .ok_or_else(|| BridgeError::PendingReconciliation {
                generation: self.activator.generation().value(),
            })?;
        pending.handlers = Some(handlers);
        self.reconcile_pending()
    }

    fn reconcile_pending(&mut self) -> Result<u64, BridgeError> {
        self.activator.reconcile()?;
        let pending = self
            .pending
            .as_ref()
            .ok_or_else(|| BridgeError::PendingReconciliation {
                generation: self.activator.generation().value(),
            })?;
        let generation = pending.generation.clone();
        let handlers = pending.handlers.clone();
        let control = self.activator.generation().value();
        if control != generation.sequence {
            return Err(BridgeError::Desynchronized {
                control,
                serving: self.serving.current_generation(),
            });
        }

        let serving_sequence = self.serving.current_generation();
        let serving_id = self.serving.current_generation_id();
        if serving_sequence == generation.sequence && serving_id == generation.id {
            self.pending = None;
            // The executable generation is published, but readiness has not yet
            // been acknowledged. Keep ingress frozen until mark_converged(token).
            self.serving.set_admission_blocked(true);
            return Ok(generation.sequence);
        }
        if serving_sequence >= generation.sequence {
            return Err(BridgeError::Desynchronized {
                control,
                serving: serving_sequence,
            });
        }

        let publication = match handlers {
            Some(handlers) => self
                .serving
                .publish_with_handlers(generation.clone(), handlers),
            None => self.serving.publish(generation.clone()),
        };
        if let Err(error) = publication {
            // A publication can swap the serving pointer and then lose its
            // acknowledgement. Inspect identity before deciding it failed.
            if self.serving.current_generation() == generation.sequence
                && self.serving.current_generation_id() == generation.id
            {
                self.pending = None;
                self.serving.set_admission_blocked(true);
                return Ok(generation.sequence);
            }
            return Err(BridgeError::Serving(error));
        }

        if self.serving.current_generation() != generation.sequence
            || self.serving.current_generation_id() != generation.id
        {
            return Err(BridgeError::Desynchronized {
                control,
                serving: self.serving.current_generation(),
            });
        }
        self.pending = None;
        self.serving.set_admission_blocked(true);
        Ok(generation.sequence)
    }

    pub fn has_pending_reconciliation(&self) -> bool {
        self.pending.is_some()
    }

    /// Acknowledge readiness for the active generation (control-side, G4).
    pub fn readiness_token(&self) -> Result<CandidateDigest, ActivationError> {
        if self.pending.is_some() {
            return Err(ActivationError::Uncertain);
        }
        let token = self.activator.readiness_token()?;
        let control = self.activator.generation();
        let serving = DigestGeneration::new(self.serving.current_generation());
        if token.generation != control || token.generation != serving {
            return Err(ActivationError::BootMismatch {
                expected: control,
                found: serving,
            });
        }
        let active_hash = self.activator.pin().hash();
        let expected_id = GenerationId::from_digest(&serving_content_digest(&active_hash));
        let serving_id = self.serving.current_generation_id();
        if expected_id != serving_id {
            return Err(ActivationError::ServingIdentity {
                expected: expected_id,
                found: serving_id,
            });
        }
        Ok(token)
    }

    /// Acknowledge only the exact generation/hash/epoch whose readiness checks
    /// were started. Callers must retain the token across asynchronous probes.
    pub fn mark_converged(&mut self, token: &CandidateDigest) -> Result<(), ActivationError> {
        if self.pending.is_some() {
            return Err(ActivationError::Uncertain);
        }
        let control = self.activator.generation();
        let serving = DigestGeneration::new(self.serving.current_generation());
        if control != serving {
            return Err(ActivationError::BootMismatch {
                expected: control,
                found: serving,
            });
        }
        let active_hash = self.activator.pin().hash();
        let expected_id = GenerationId::from_digest(&serving_content_digest(&active_hash));
        let serving_id = self.serving.current_generation_id();
        if expected_id != serving_id {
            return Err(ActivationError::ServingIdentity {
                expected: expected_id,
                found: serving_id,
            });
        }
        self.activator.mark_converged(token)?;
        if self.activator.state() == RolloutState::Converged {
            self.serving.set_admission_blocked(false);
        }
        Ok(())
    }

    /// Raise the durable control epoch, freezing older candidates (RUN-003).
    pub fn bump_epoch(&mut self) -> Result<ControlEpoch, ActivationError> {
        if self.pending.is_some() {
            return Err(ActivationError::Uncertain);
        }
        self.activator.bump_epoch()
    }

    /// The control plane's pin-once-at-entry digest projection.
    pub fn pin(&self) -> Arc<RuntimeSnapshot> {
        self.activator.pin()
    }

    /// The active generation on the control plane.
    pub fn generation(&self) -> u64 {
        self.activator.generation().value()
    }

    /// The active generation on the serving plane. Equal to [`Self::generation`]
    /// whenever the bridge is the sole serving publisher (the lockstep invariant).
    pub fn serving_generation(&self) -> u64 {
        self.serving.current_generation()
    }

    /// The G4 rollout report: desired and active digests, separately.
    pub fn status(&self) -> RolloutStatus {
        self.activator.status()
    }

    /// Borrow the underlying control-plane [`Activator`].
    pub fn activator(&self) -> &Activator {
        &self.activator
    }
}
