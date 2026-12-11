//! Durable per-node serving reconciliation contracts (KF18).
//!
//! The node projection is operational evidence, never activation authority.
//! Every record is bound to the exact KF17 activation identity and process
//! incarnation. Stores must append the event and update the projection in one
//! transaction, with a compare-and-swap on `state_sequence`.

use eghil_foundation::{futures::BoxFuture, AppError};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::runtime_activation::{validate_authority_key, RuntimeGenerationRef};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeServingNodeStatus {
    Observed,
    Fetching,
    Verified,
    Materialized,
    Published,
    Probing,
    Ready,
    Serving,
    Failed,
    Uncertain,
    Superseded,
}

impl RuntimeServingNodeStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Observed => "observed",
            Self::Fetching => "fetching",
            Self::Verified => "verified",
            Self::Materialized => "materialized",
            Self::Published => "published",
            Self::Probing => "probing",
            Self::Ready => "ready",
            Self::Serving => "serving",
            Self::Failed => "failed",
            Self::Uncertain => "uncertain",
            Self::Superseded => "superseded",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeServingNodeIdentity {
    pub authority_key: String,
    /// Stable deployment identity, not a process id or hostname supplied by a request.
    pub node_id: String,
    /// Fresh UUID for every process incarnation; never reused across restarts.
    pub node_incarnation_id: Uuid,
    pub activation_id: Uuid,
    pub authority_event_sequence: u64,
    pub fencing_epoch: u64,
    pub generation: RuntimeGenerationRef,
}

impl RuntimeServingNodeIdentity {
    pub fn validate(&self) -> Result<(), AppError> {
        validate_authority_key(&self.authority_key)?;
        if self.node_id.is_empty()
            || self.node_id.len() > 128
            || !self.node_id.is_ascii()
            || self
                .node_id
                .bytes()
                .any(|b| b.is_ascii_control() || b == b' ')
        {
            return Err(AppError::validation(
                "serving node id must be 1..128 printable non-space ASCII bytes",
            ));
        }
        if self.node_incarnation_id.is_nil() || self.activation_id.is_nil() {
            return Err(AppError::validation(
                "serving node incarnation and activation ids must not be nil",
            ));
        }
        if self.authority_event_sequence == 0 || self.fencing_epoch == 0 {
            return Err(AppError::validation(
                "serving node authority sequence and fencing epoch must be greater than zero",
            ));
        }
        self.generation.validate()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeServingNodeRecord {
    pub identity: RuntimeServingNodeIdentity,
    pub status: RuntimeServingNodeStatus,
    pub state_sequence: u64,
    pub runtime_snapshot_sha256: Option<String>,
    pub executable_bundle_sha256: Option<String>,
    pub verification_report_sha256: Option<String>,
    pub readiness_report_sha256: Option<String>,
    /// Bounded machine-readable code only; never persist arbitrary exception text.
    pub failure_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeServingNodeTransition {
    pub identity: RuntimeServingNodeIdentity,
    /// Stable idempotency key for an externally retried transition.
    pub operation_id: Uuid,
    /// None is permitted only for the first `observed` event.
    pub expected_state_sequence: Option<u64>,
    pub next_status: RuntimeServingNodeStatus,
    pub runtime_snapshot_sha256: Option<String>,
    pub executable_bundle_sha256: Option<String>,
    pub verification_report_sha256: Option<String>,
    pub readiness_report_sha256: Option<String>,
    pub failure_code: Option<String>,
}

impl RuntimeServingNodeTransition {
    pub fn validate(&self) -> Result<(), AppError> {
        self.identity.validate()?;
        if self.operation_id.is_nil() {
            return Err(AppError::validation(
                "serving node transition operation id must not be nil",
            ));
        }
        if self.expected_state_sequence.is_none()
            && self.next_status != RuntimeServingNodeStatus::Observed
        {
            return Err(AppError::validation(
                "the first serving node event must be observed",
            ));
        }
        for (name, value) in [
            (
                "runtime snapshot digest",
                self.runtime_snapshot_sha256.as_deref(),
            ),
            (
                "executable bundle digest",
                self.executable_bundle_sha256.as_deref(),
            ),
            (
                "verification report digest",
                self.verification_report_sha256.as_deref(),
            ),
            (
                "readiness report digest",
                self.readiness_report_sha256.as_deref(),
            ),
        ] {
            if let Some(value) = value {
                validate_sha256(name, value)?;
            }
        }
        if let Some(code) = &self.failure_code {
            if code.is_empty()
                || code.len() > 64
                || !code
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            {
                return Err(AppError::validation(
                    "serving node failure code must match [a-z0-9_-]{1,64}",
                ));
            }
        }
        if self.next_status == RuntimeServingNodeStatus::Failed && self.failure_code.is_none() {
            return Err(AppError::validation(
                "failed serving node transition requires a bounded failure code",
            ));
        }
        if self.next_status == RuntimeServingNodeStatus::Verified
            && (self.verification_report_sha256.is_none()
                || self.executable_bundle_sha256.is_none())
        {
            return Err(AppError::validation("verified serving node transition requires verification and executable bundle digests"));
        }
        if self.next_status == RuntimeServingNodeStatus::Materialized
            && (self.runtime_snapshot_sha256.is_none() || self.executable_bundle_sha256.is_none())
        {
            return Err(AppError::validation("materialized serving node transition requires snapshot and executable bundle digests"));
        }
        if self.next_status == RuntimeServingNodeStatus::Ready
            && self.readiness_report_sha256.is_none()
        {
            return Err(AppError::validation(
                "ready serving node transition requires a readiness report digest",
            ));
        }
        Ok(())
    }
}

fn validate_sha256(name: &str, value: &str) -> Result<(), AppError> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(AppError::validation(format!(
            "{name} must be 64 lowercase hexadecimal characters"
        )));
    }
    Ok(())
}

/// Validates the state-machine edge before persistence. The adapter repeats
/// this check after locking the current projection; callers cannot bypass CAS.
pub fn validate_node_transition(
    current: Option<&RuntimeServingNodeRecord>,
    next: &RuntimeServingNodeTransition,
) -> Result<(), AppError> {
    next.validate()?;
    let Some(current) = current else {
        if next.expected_state_sequence.is_some()
            || next.next_status != RuntimeServingNodeStatus::Observed
        {
            return Err(AppError::conflict(
                "first serving node transition must be observed with no expected sequence",
            ));
        }
        return Ok(());
    };
    if next.expected_state_sequence != Some(current.state_sequence) {
        return Err(AppError::conflict(
            "serving node state compare-and-swap sequence mismatch",
        ));
    }
    if current.identity != next.identity {
        // A new process incarnation may take over the stable node id only by
        // starting a fresh observed record at the exact prior state sequence.
        // The database adapter additionally proves the prior admission lease
        // has expired before accepting this branch.
        if next.identity.authority_key != current.identity.authority_key
            || next.identity.node_id != current.identity.node_id
            || next.next_status != RuntimeServingNodeStatus::Observed
        {
            return Err(AppError::conflict("serving node identity rollover must preserve the stable node key and begin with observed"));
        }
        return Ok(());
    }
    let allowed = match current.status {
        RuntimeServingNodeStatus::Observed => matches!(
            next.next_status,
            RuntimeServingNodeStatus::Fetching
                | RuntimeServingNodeStatus::Failed
                | RuntimeServingNodeStatus::Uncertain
                | RuntimeServingNodeStatus::Superseded
        ),
        RuntimeServingNodeStatus::Fetching => matches!(
            next.next_status,
            RuntimeServingNodeStatus::Verified
                | RuntimeServingNodeStatus::Failed
                | RuntimeServingNodeStatus::Uncertain
                | RuntimeServingNodeStatus::Superseded
        ),
        RuntimeServingNodeStatus::Verified => matches!(
            next.next_status,
            RuntimeServingNodeStatus::Materialized
                | RuntimeServingNodeStatus::Failed
                | RuntimeServingNodeStatus::Uncertain
                | RuntimeServingNodeStatus::Superseded
        ),
        RuntimeServingNodeStatus::Materialized => matches!(
            next.next_status,
            RuntimeServingNodeStatus::Published
                | RuntimeServingNodeStatus::Failed
                | RuntimeServingNodeStatus::Uncertain
                | RuntimeServingNodeStatus::Superseded
        ),
        RuntimeServingNodeStatus::Published => matches!(
            next.next_status,
            RuntimeServingNodeStatus::Probing
                | RuntimeServingNodeStatus::Failed
                | RuntimeServingNodeStatus::Uncertain
                | RuntimeServingNodeStatus::Superseded
        ),
        RuntimeServingNodeStatus::Probing => matches!(
            next.next_status,
            RuntimeServingNodeStatus::Ready
                | RuntimeServingNodeStatus::Failed
                | RuntimeServingNodeStatus::Uncertain
                | RuntimeServingNodeStatus::Superseded
        ),
        RuntimeServingNodeStatus::Ready => matches!(
            next.next_status,
            RuntimeServingNodeStatus::Serving
                | RuntimeServingNodeStatus::Failed
                | RuntimeServingNodeStatus::Superseded
                | RuntimeServingNodeStatus::Uncertain
        ),
        RuntimeServingNodeStatus::Serving => matches!(
            next.next_status,
            RuntimeServingNodeStatus::Serving
                | RuntimeServingNodeStatus::Failed
                | RuntimeServingNodeStatus::Superseded
                | RuntimeServingNodeStatus::Uncertain
        ),
        RuntimeServingNodeStatus::Uncertain => matches!(
            next.next_status,
            RuntimeServingNodeStatus::Fetching
                | RuntimeServingNodeStatus::Verified
                | RuntimeServingNodeStatus::Materialized
                | RuntimeServingNodeStatus::Published
                | RuntimeServingNodeStatus::Probing
                | RuntimeServingNodeStatus::Ready
                | RuntimeServingNodeStatus::Serving
                | RuntimeServingNodeStatus::Failed
                | RuntimeServingNodeStatus::Superseded
        ),
        // A failed activation remains terminal, but a later committed KF17
        // activation must still be able to close out its old node record as
        // superseded. The adapters independently prove the replacement head.
        RuntimeServingNodeStatus::Failed => {
            next.next_status == RuntimeServingNodeStatus::Superseded
        }
        RuntimeServingNodeStatus::Superseded => false,
    };
    if !allowed {
        return Err(AppError::conflict(format!(
            "illegal serving node state transition {} -> {}",
            current.status.as_str(),
            next.next_status.as_str()
        )));
    }
    if current.state_sequence == u64::MAX {
        return Err(AppError::persistence(
            "serving node state sequence exhausted",
        ));
    }
    Ok(())
}

/// Durable per-node state projection plus append-only event history.
pub trait RuntimeServingNodeLedger: Send + Sync {
    fn read<'a>(
        &'a self,
        authority_key: &'a str,
        node_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeServingNodeRecord>, AppError>>;

    fn transition<'a>(
        &'a self,
        transition: RuntimeServingNodeTransition,
    ) -> BoxFuture<'a, Result<RuntimeServingNodeRecord, AppError>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity() -> RuntimeServingNodeIdentity {
        RuntimeServingNodeIdentity {
            authority_key: "prod-eu".into(),
            node_id: "edge-01".into(),
            node_incarnation_id: Uuid::new_v4(),
            activation_id: Uuid::new_v4(),
            authority_event_sequence: 8,
            fencing_epoch: 5,
            generation: RuntimeGenerationRef {
                generation: 12,
                sha256: "a".repeat(64),
            },
        }
    }

    fn transition(
        next_status: RuntimeServingNodeStatus,
        expected: Option<u64>,
    ) -> RuntimeServingNodeTransition {
        RuntimeServingNodeTransition {
            identity: identity(),
            operation_id: Uuid::new_v4(),
            expected_state_sequence: expected,
            next_status,
            runtime_snapshot_sha256: None,
            executable_bundle_sha256: None,
            verification_report_sha256: None,
            readiness_report_sha256: None,
            failure_code: None,
        }
    }

    #[test]
    fn first_event_must_be_observed() {
        assert!(validate_node_transition(
            None,
            &transition(RuntimeServingNodeStatus::Fetching, None)
        )
        .is_err());
        assert!(validate_node_transition(
            None,
            &transition(RuntimeServingNodeStatus::Observed, None)
        )
        .is_ok());
    }

    #[test]
    fn state_machine_rejects_skipping_verification_or_regressing() {
        let mut observed = RuntimeServingNodeRecord {
            identity: identity(),
            status: RuntimeServingNodeStatus::Observed,
            state_sequence: 1,
            runtime_snapshot_sha256: None,
            executable_bundle_sha256: None,
            verification_report_sha256: None,
            readiness_report_sha256: None,
            failure_code: None,
        };
        let mut skipped = transition(RuntimeServingNodeStatus::Published, Some(1));
        skipped.identity = observed.identity.clone();
        assert!(validate_node_transition(Some(&observed), &skipped).is_err());
        let mut next = transition(RuntimeServingNodeStatus::Fetching, Some(1));
        next.identity = observed.identity.clone();
        assert!(validate_node_transition(Some(&observed), &next).is_ok());
        observed.status = RuntimeServingNodeStatus::Serving;
        let mut regress = transition(RuntimeServingNodeStatus::Verified, Some(1));
        regress.identity = observed.identity.clone();
        assert!(validate_node_transition(Some(&observed), &regress).is_err());
    }

    #[test]
    fn authority_cursor_rebase_requires_a_new_observed_event_but_not_a_new_process() {
        let old_identity = identity();
        let current = RuntimeServingNodeRecord {
            identity: old_identity.clone(),
            status: RuntimeServingNodeStatus::Serving,
            state_sequence: 9,
            runtime_snapshot_sha256: Some("1".repeat(64)),
            executable_bundle_sha256: Some("2".repeat(64)),
            verification_report_sha256: Some("3".repeat(64)),
            readiness_report_sha256: Some("4".repeat(64)),
            failure_code: None,
        };
        let mut rebased = old_identity;
        rebased.authority_event_sequence += 2;
        rebased.fencing_epoch += 1;
        let transition = RuntimeServingNodeTransition {
            identity: rebased.clone(),
            operation_id: Uuid::new_v4(),
            expected_state_sequence: Some(current.state_sequence),
            next_status: RuntimeServingNodeStatus::Observed,
            runtime_snapshot_sha256: None,
            executable_bundle_sha256: None,
            verification_report_sha256: None,
            readiness_report_sha256: None,
            failure_code: None,
        };
        assert!(validate_node_transition(Some(&current), &transition).is_ok());
        let mut invalid = transition.clone();
        invalid.next_status = RuntimeServingNodeStatus::Serving;
        assert!(validate_node_transition(Some(&current), &invalid).is_err());
    }

    #[test]
    fn committed_replacement_can_supersede_a_failed_node_record() {
        let current = RuntimeServingNodeRecord {
            identity: identity(),
            status: RuntimeServingNodeStatus::Failed,
            state_sequence: 3,
            runtime_snapshot_sha256: None,
            executable_bundle_sha256: None,
            verification_report_sha256: None,
            readiness_report_sha256: None,
            failure_code: Some("artifact_verification_contract_invalid".into()),
        };
        let mut next = transition(RuntimeServingNodeStatus::Superseded, Some(3));
        next.identity = current.identity.clone();
        assert!(validate_node_transition(Some(&current), &next).is_ok());
        next.next_status = RuntimeServingNodeStatus::Fetching;
        assert!(validate_node_transition(Some(&current), &next).is_err());
    }

    #[test]
    fn readiness_requires_report_digest_and_exact_identity() {
        let mut ready = transition(RuntimeServingNodeStatus::Ready, Some(6));
        assert!(ready.validate().is_err());
        ready.readiness_report_sha256 = Some("b".repeat(64));
        assert!(ready.validate().is_ok());
        ready.identity.generation.sha256 = "B".repeat(64);
        assert!(ready.validate().is_err());
    }
}

/// The database-issued admission lease that allows this exact node incarnation
/// to accept new requests for one committed activation. The TTL is bounded by
/// policy in the adapter; it is not a wall-clock timestamp supplied by a node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeServingAdmissionLease {
    pub identity: RuntimeServingNodeIdentity,
    pub lease_id: Uuid,
    pub ttl_millis: u64,
}

impl RuntimeServingAdmissionLease {
    pub fn validate(&self) -> Result<(), AppError> {
        self.identity.validate()?;
        if self.lease_id.is_nil() {
            return Err(AppError::validation(
                "serving admission lease id must not be nil",
            ));
        }
        if !(1_000..=60_000).contains(&self.ttl_millis) {
            return Err(AppError::validation(
                "serving admission lease TTL must be between 1000 and 60000 milliseconds",
            ));
        }
        Ok(())
    }
}

/// Durable DB-clock lease for serving admission. Acquiring/renewing is allowed
/// only while the requested activation is still the committed head and no
/// newer activation is pending. Re-acquiring the same live `lease_id` and exact
/// identity is an idempotent retry that refreshes expiry from database time;
/// changing any identity field is a conflict. KF17 commit takes the conflicting
/// head lock and refuses to commit until every old lease has expired or been
/// released. Release is called only after local ingress has been blocked.
pub trait RuntimeServingAdmissionAuthority: Send + Sync {
    fn acquire<'a>(
        &'a self,
        lease: RuntimeServingAdmissionLease,
    ) -> BoxFuture<'a, Result<(), AppError>>;

    fn renew<'a>(
        &'a self,
        lease: RuntimeServingAdmissionLease,
    ) -> BoxFuture<'a, Result<(), AppError>>;

    fn release<'a>(
        &'a self,
        authority_key: &'a str,
        node_id: &'a str,
        node_incarnation_id: Uuid,
        lease_id: Uuid,
    ) -> BoxFuture<'a, Result<bool, AppError>>;
}
