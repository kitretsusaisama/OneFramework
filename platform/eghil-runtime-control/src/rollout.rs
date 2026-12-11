//! Desired-vs-active reporting and rollout state (ADR 0028 §8).
//!
//! `harness-tester/ARCHITECTURE-CONTRACT.md` G4 states two things this module
//! exists to make un-collapsible: "Every serving node reports desired and active
//! release digests separately" and "Rollout is not called converged until
//! required nodes acknowledge the digest and pass readiness." So
//! [`RolloutStatus`] carries [`desired`](RolloutStatus::desired) and
//! [`active`](RolloutStatus::active) as distinct digests, and
//! [`RolloutState::Converged`] is only reachable through an explicit readiness
//! acknowledgement — never as a side effect of a swap.
//!
//! Multi-node propagation stays deferred (root ADR 0015 "deliberate
//! deferrals"); the one-node process still reports both halves, so a later
//! cluster view adds nodes to the same shape instead of redefining it.

use eghil_runtime_data_plane::{Generation, RuntimeSnapshot, SnapshotHash};
use serde::{Deserialize, Serialize};

use crate::candidate::{Candidate, ControlEpoch};

/// The digest of a generation that is serving.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotDigest {
    pub generation: Generation,
    pub hash: SnapshotHash,
}

impl SnapshotDigest {
    pub fn of(snapshot: &RuntimeSnapshot) -> Self {
        Self {
            generation: snapshot.generation,
            hash: snapshot.hash(),
        }
    }
}

/// The digest of a generation the control plane wants, with the epoch that
/// intent carried — an acknowledged digest is only meaningful with its epoch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateDigest {
    pub generation: Generation,
    pub hash: SnapshotHash,
    pub epoch: ControlEpoch,
}

impl CandidateDigest {
    pub fn of(candidate: &Candidate) -> Self {
        Self {
            generation: candidate.generation(),
            hash: candidate.hash(),
            epoch: candidate.epoch,
        }
    }
}

/// Where the rollout stands. The states map to the durable journal events, so a
/// restarted process can name its own state without guessing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RolloutState {
    /// Nothing has been asked for beyond the boot generation.
    Idle,
    /// A candidate is validated and awaiting publication.
    Prepared,
    /// A generation is serving but readiness has not been acknowledged (G4).
    Activating,
    /// The active digest was acknowledged and readiness passed.
    Converged,
    /// The last candidate was refused; the active generation never changed.
    Rejected,
    /// A journal acknowledgement or publication outcome is uncertain. No new
    /// activation may proceed until journal and active snapshot are reconciled.
    Uncertain,
}

/// What one serving process reports about itself (G4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RolloutStatus {
    /// Stable for the life of the process, different after a restart, so a
    /// reader can tell "activated" from "restarted". Supplied by the host: this
    /// crate does not mint a second process identity (ADR 0028 §9).
    pub process_instance_id: String,
    /// The release the control plane wants, if it has asked for one.
    pub desired: Option<CandidateDigest>,
    /// The release actually serving.
    pub active: SnapshotDigest,
    pub epoch: ControlEpoch,
    pub state: RolloutState,
    /// The high-risk policy deadline pinned by the activation that produced
    /// [`active`](Self::active). `None` means no deadline was pinned.
    pub high_risk_deadline_ms: Option<u64>,
}

impl RolloutStatus {
    /// True when the wanted digest is the serving digest.
    pub fn desired_is_active(&self) -> bool {
        self.desired.as_ref().is_some_and(|desired| {
            desired.generation == self.active.generation && desired.hash == self.active.hash
        })
    }

    pub fn is_converged(&self) -> bool {
        self.state == RolloutState::Converged
    }

    /// True when the pinned policy deadline has passed at `now_ms`.
    pub fn policy_deadline_passed(&self, now_ms: u64) -> bool {
        self.high_risk_deadline_ms
            .is_some_and(|deadline| now_ms >= deadline)
    }

    /// Whether a consumer must refuse to act on this generation.
    ///
    /// A passed high-risk deadline fails closed, and a control-plane outage
    /// cannot clear it: with no new candidate arriving, `desired` stays absent
    /// and the deadline stays passed (`RUN-006`). Only a new activation — which
    /// requires the control plane to be reachable — resets it.
    pub fn fails_closed(&self, now_ms: u64) -> bool {
        self.policy_deadline_passed(now_ms)
    }
}

#[cfg(test)]
mod tests {
    use eghil_foundation::{AuthorizationRevision, FeatureRevision};
    use eghil_runtime_data_plane::{ConfigRevision, ModulePins, RouteRevision};

    use super::*;
    use crate::candidate::{RiskLevel, ValidationReport};

    fn snapshot(generation: u64) -> RuntimeSnapshot {
        RuntimeSnapshot::new(
            Generation::new(generation),
            RouteRevision {
                manifests_hash: "a".repeat(64),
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

    /// A status whose *wanted* generation is `desired` and whose *serving*
    /// generation is `active` — the two halves G4 refuses to collapse.
    fn status(desired: u64, active: u64, deadline: Option<u64>) -> RolloutStatus {
        let candidate = Candidate::prepare(
            snapshot(desired),
            ControlEpoch::FIRST,
            RiskLevel::Standard,
            ValidationReport::all_passing(),
            deadline,
        )
        .expect("prepared");
        RolloutStatus {
            process_instance_id: "proc-1".to_string(),
            desired: Some(CandidateDigest::of(&candidate)),
            active: SnapshotDigest::of(&snapshot(active)),
            epoch: ControlEpoch::FIRST,
            state: RolloutState::Activating,
            high_risk_deadline_ms: deadline,
        }
    }

    #[test]
    fn desired_and_active_are_reported_apart() {
        let pending = status(2, 1, None);
        assert!(
            !pending.desired_is_active(),
            "an intent that has not been published cannot report itself met"
        );
        assert!(!pending.is_converged());
        assert_ne!(
            pending.desired.as_ref().expect("desired").generation,
            pending.active.generation,
            "an unacknowledged intent stays visible as an unmet intent"
        );
    }

    #[test]
    fn a_converged_report_names_the_same_digest_twice() {
        let mut converged = status(4, 3, None);
        assert!(!converged.desired_is_active());
        converged.active = SnapshotDigest::of(&snapshot(4));
        assert!(
            !converged.is_converged(),
            "the digests matching is not readiness - only an acknowledgement is"
        );
        converged.state = RolloutState::Converged;
        assert!(converged.desired_is_active());
        assert!(converged.is_converged());
    }

    #[test]
    fn an_expired_high_risk_policy_fails_closed_and_an_outage_does_not_help() {
        let expired = status(5, 5, Some(1_000));
        assert!(
            expired.fails_closed(1_000),
            "the deadline itself fails closed"
        );
        assert!(expired.fails_closed(1_500));
        assert!(
            expired.desired.is_some() && expired.state == RolloutState::Activating,
            "the outage case: nothing new arrived to clear the deadline"
        );

        let fresh = status(5, 5, Some(9_000));
        assert!(!fresh.fails_closed(1_500));

        let unpinned = status(5, 5, None);
        assert!(!unpinned.fails_closed(u64::MAX));
    }

    #[test]
    fn digests_follow_the_generation_and_the_revision_too() {
        let plain = SnapshotDigest::of(&snapshot(7));
        let mut moved = snapshot(7);
        moved.config.hash = "d".repeat(64);
        assert_eq!(plain.generation, SnapshotDigest::of(&moved).generation);
        assert_ne!(plain.hash, SnapshotDigest::of(&moved).hash);
    }

    #[test]
    fn status_round_trips_and_refuses_unknown_fields() {
        let status = status(6, 7, Some(7));
        let bytes = serde_json::to_vec(&status).expect("serializable");
        let parsed: RolloutStatus = serde_json::from_slice(&bytes).expect("round trip");
        assert_eq!(parsed, status);

        let mut value: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        value["generation"] = serde_json::Value::from(99);
        assert!(serde_json::from_value::<RolloutStatus>(value).is_err());
    }
}
