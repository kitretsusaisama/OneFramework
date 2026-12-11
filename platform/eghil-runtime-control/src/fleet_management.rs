//! KF19 privileged fleet-management application facade.
//!
//! Transport handlers must authenticate and authorize the operator before
//! invoking this facade. The database adapters remain the transaction and
//! state-machine authority; this module keeps administrative operations typed
//! and prevents callers from inventing status transitions ad hoc.

use std::sync::Arc;

use eghil_contracts::{RuntimeFleetHostAttestationReceipt, RuntimeFleetTrustLedger};
use eghil_contracts::{
    RuntimeFleetMemberRecord, RuntimeFleetMemberStatus, RuntimeFleetMembershipTransition,
    RuntimeServingFleetAuthority, RuntimeServingFleetStatus,
};
use eghil_foundation::AppError;
use uuid::Uuid;

#[derive(Clone)]
pub struct RuntimeFleetManager {
    authority: Arc<dyn RuntimeServingFleetAuthority>,
}

impl RuntimeFleetManager {
    pub fn new(authority: Arc<dyn RuntimeServingFleetAuthority>) -> Self {
        Self { authority }
    }

    pub async fn status(
        &self,
        authority_key: &str,
    ) -> Result<Option<RuntimeServingFleetStatus>, AppError> {
        self.authority.read_status(authority_key).await
    }

    pub async fn member(
        &self,
        authority_key: &str,
        node_id: &str,
    ) -> Result<Option<RuntimeFleetMemberRecord>, AppError> {
        self.authority.read_member(authority_key, node_id).await
    }

    /// Add an explicit expected-node entry. This is the only valid first event
    /// for a stable node ID; a missing heartbeat never creates membership.
    pub async fn declare_expected(
        &self,
        authority_key: &str,
        node_id: &str,
        operation_id: Uuid,
    ) -> Result<RuntimeFleetMemberRecord, AppError> {
        self.authority
            .transition(RuntimeFleetMembershipTransition {
                authority_key: authority_key.to_owned(),
                node_id: node_id.to_owned(),
                operation_id,
                expected_membership_epoch: None,
                next_status: RuntimeFleetMemberStatus::Expected,
                node_incarnation_id: None,
                protocol_version: 0,
                capabilities_sha256: None,
                failure_code: None,
            })
            .await
    }

    /// Legacy enrollment is deliberately disabled in KF20. A node must first
    /// complete challenge-bound signature and host-identity verification, then
    /// use `enroll_attested` with the durable receipt returned by that flow.
    #[deprecated(note = "KF20 requires challenge-bound host attestation; use enroll_attested")]
    pub async fn enroll(
        &self,
        _authority_key: &str,
        _node_id: &str,
        _operation_id: Uuid,
        _expected_membership_epoch: u64,
        _incarnation: Uuid,
        _protocol_version: u32,
        _capabilities_sha256: String,
    ) -> Result<RuntimeFleetMemberRecord, AppError> {
        Err(AppError::denied(
            "KF20 fleet enrollment requires a fresh verified host-attestation receipt",
        ))
    }

    /// Enroll only the exact process incarnation represented by the most recent
    /// durable, unexpired, policy-current cryptographic host-attestation receipt.
    pub async fn enroll_attested(
        &self,
        trust_ledger: &dyn RuntimeFleetTrustLedger,
        authority_key: &str,
        node_id: &str,
        operation_id: Uuid,
        expected_membership_epoch: u64,
        receipt: &RuntimeFleetHostAttestationReceipt,
        now_unix_ms: i64,
    ) -> Result<RuntimeFleetMemberRecord, AppError> {
        receipt.validate()?;
        let latest = trust_ledger
            .read_latest(authority_key, node_id)
            .await?
            .ok_or_else(|| AppError::denied("KF20 host has no durable attestation receipt"))?;
        let policy = trust_ledger
            .read_policy(authority_key)
            .await?
            .ok_or_else(|| AppError::denied("KF20 active fleet trust policy is missing"))?;
        policy.validate()?;
        let expected_identity = trust_ledger
            .read_expected_host_identity(authority_key, node_id)
            .await?
            .ok_or_else(|| {
                AppError::denied(
                    "KF20 enrollment requires an operator-pinned expected host identity",
                )
            })?;
        expected_identity.validate()?;
        if receipt.host_identity_epoch != expected_identity.identity_epoch
            || receipt.host_identity_issuer != expected_identity.host_identity_issuer
            || receipt.host_identity_sha256 != expected_identity.host_identity_sha256
        {
            return Err(AppError::denied(
                "KF20 attestation no longer matches the operator-pinned host identity",
            ));
        }
        let max_age = i64::try_from(
            policy
                .max_attestation_age_ms
                .saturating_add(policy.clock_skew_allowance_ms),
        )
        .unwrap_or(i64::MAX);
        if latest.attestation_id != receipt.attestation_id
            || latest.node_incarnation_id != receipt.node_incarnation_id
            || latest.challenge_id != receipt.challenge_id
            || latest.policy_epoch != receipt.policy_epoch
            || latest.policy_epoch != policy.policy_epoch
            || latest.trust_root_sha256 != receipt.trust_root_sha256
            || latest.trust_root_sha256 != policy.trust_root_sha256
            || latest.expires_at_unix_ms <= now_unix_ms
            || now_unix_ms.saturating_sub(latest.issued_at_unix_ms) > max_age
            || latest.authority_key != authority_key
            || latest.node_id != node_id
        {
            return Err(AppError::denied(
                "KF20 host-attestation receipt is stale, superseded or bound to another node",
            ));
        }
        let current = self
            .authority
            .read_member(authority_key, node_id)
            .await?
            .ok_or_else(|| {
                AppError::conflict("KF20 enrollment requires an expected fleet member")
            })?;
        if current.membership_epoch != expected_membership_epoch
            || !matches!(
                current.status,
                RuntimeFleetMemberStatus::Expected | RuntimeFleetMemberStatus::Drained
            )
        {
            return Err(AppError::conflict(
                "KF20 enrollment requires the current Expected or Drained membership epoch",
            ));
        }
        self.authority
            .transition(RuntimeFleetMembershipTransition {
                authority_key: authority_key.to_owned(),
                node_id: node_id.to_owned(),
                operation_id,
                expected_membership_epoch: Some(expected_membership_epoch),
                next_status: RuntimeFleetMemberStatus::Enrolled,
                node_incarnation_id: Some(receipt.node_incarnation_id),
                protocol_version: receipt.protocol_version,
                capabilities_sha256: Some(receipt.capabilities_sha256.clone()),
                failure_code: None,
            })
            .await
    }

    /// Begin drain. The DB admission authority rejects subsequent renewals;
    /// the serving host must also close its local ingress gate.
    pub async fn begin_drain(
        &self,
        authority_key: &str,
        node_id: &str,
        operation_id: Uuid,
        expected_membership_epoch: u64,
    ) -> Result<RuntimeFleetMemberRecord, AppError> {
        let current = self
            .authority
            .read_member(authority_key, node_id)
            .await?
            .ok_or_else(|| {
                AppError::conflict("KF19 cannot drain a node absent from the expected inventory")
            })?;
        if current.membership_epoch != expected_membership_epoch {
            return Err(AppError::conflict(
                "KF19 drain expected membership epoch does not match current member",
            ));
        }
        if current.status == RuntimeFleetMemberStatus::Draining {
            return Ok(current);
        }
        if !matches!(
            current.status,
            RuntimeFleetMemberStatus::Enrolled | RuntimeFleetMemberStatus::Serving
        ) {
            return Err(AppError::conflict(
                "KF19 begin-drain requires Enrolled or Serving membership",
            ));
        }
        self.authority
            .transition(RuntimeFleetMembershipTransition {
                authority_key: authority_key.to_owned(),
                node_id: node_id.to_owned(),
                operation_id,
                expected_membership_epoch: Some(current.membership_epoch),
                next_status: RuntimeFleetMemberStatus::Draining,
                node_incarnation_id: current.node_incarnation_id,
                protocol_version: current.protocol_version,
                capabilities_sha256: current.capabilities_sha256,
                failure_code: None,
            })
            .await
    }

    /// Confirm drain only after the local ingress gate is closed and the DB
    /// adapter confirms that no live admission lease remains.
    pub async fn confirm_drained(
        &self,
        authority_key: &str,
        node_id: &str,
        operation_id: Uuid,
        expected_membership_epoch: u64,
    ) -> Result<RuntimeFleetMemberRecord, AppError> {
        let current = self
            .authority
            .read_member(authority_key, node_id)
            .await?
            .ok_or_else(|| AppError::conflict("KF19 cannot complete drain for an unknown node"))?;
        if current.membership_epoch != expected_membership_epoch
            || current.status != RuntimeFleetMemberStatus::Draining
        {
            return Err(AppError::conflict(
                "KF19 confirm-drained requires the current Draining epoch",
            ));
        }
        self.authority
            .transition(RuntimeFleetMembershipTransition {
                authority_key: authority_key.to_owned(),
                node_id: node_id.to_owned(),
                operation_id,
                expected_membership_epoch: Some(current.membership_epoch),
                next_status: RuntimeFleetMemberStatus::Drained,
                node_incarnation_id: current.node_incarnation_id,
                protocol_version: current.protocol_version,
                capabilities_sha256: current.capabilities_sha256,
                failure_code: None,
            })
            .await
    }

    /// Quarantine blocks all future admission/renewal. The DB adapter preserves
    /// an outstanding lease's original expiry so its earlier local KF18
    /// deadline has elapsed before an operator can retire the member.
    pub async fn quarantine(
        &self,
        authority_key: &str,
        node_id: &str,
        operation_id: Uuid,
        expected_membership_epoch: u64,
        failure_code: String,
    ) -> Result<RuntimeFleetMemberRecord, AppError> {
        let current = self
            .authority
            .read_member(authority_key, node_id)
            .await?
            .ok_or_else(|| AppError::conflict("KF19 cannot quarantine an unknown fleet member"))?;
        if current.membership_epoch != expected_membership_epoch {
            return Err(AppError::conflict(
                "KF19 quarantine expected membership epoch does not match current member",
            ));
        }
        self.authority
            .transition(RuntimeFleetMembershipTransition {
                authority_key: authority_key.to_owned(),
                node_id: node_id.to_owned(),
                operation_id,
                expected_membership_epoch: Some(current.membership_epoch),
                next_status: RuntimeFleetMemberStatus::Quarantined,
                node_incarnation_id: current.node_incarnation_id,
                protocol_version: current.protocol_version,
                capabilities_sha256: current.capabilities_sha256,
                failure_code: Some(failure_code),
            })
            .await
    }

    pub async fn retire(
        &self,
        authority_key: &str,
        node_id: &str,
        operation_id: Uuid,
        expected_membership_epoch: u64,
    ) -> Result<RuntimeFleetMemberRecord, AppError> {
        let current = self
            .authority
            .read_member(authority_key, node_id)
            .await?
            .ok_or_else(|| AppError::conflict("KF19 cannot retire an unknown fleet member"))?;
        if current.membership_epoch != expected_membership_epoch {
            return Err(AppError::conflict(
                "KF19 retirement expected membership epoch does not match current member",
            ));
        }
        if !matches!(
            current.status,
            RuntimeFleetMemberStatus::Expected
                | RuntimeFleetMemberStatus::Drained
                | RuntimeFleetMemberStatus::Quarantined
        ) {
            return Err(AppError::conflict(
                "KF19 retirement requires Expected, Drained or Quarantined state",
            ));
        }
        self.authority
            .transition(RuntimeFleetMembershipTransition {
                authority_key: authority_key.to_owned(),
                node_id: node_id.to_owned(),
                operation_id,
                expected_membership_epoch: Some(current.membership_epoch),
                next_status: RuntimeFleetMemberStatus::Retired,
                node_incarnation_id: current.node_incarnation_id,
                protocol_version: current.protocol_version,
                capabilities_sha256: current.capabilities_sha256,
                // Retired is a terminal neutral state; quarantine reason codes are
                // retained in the immutable prior event, not copied into projection.
                failure_code: None,
            })
            .await
    }

    /// Seal or re-attest only the exact fleet snapshot an operator has reviewed.
    /// The transport caller is responsible for recording the authenticated
    /// operator and change-ticket approval outside this database-level receipt.
    pub async fn seal_reviewed_inventory(
        &self,
        authority_key: &str,
        expected_membership_epoch: u64,
        expected_inventory_sha256: &str,
    ) -> Result<RuntimeServingFleetStatus, AppError> {
        let status = self
            .authority
            .read_status(authority_key)
            .await?
            .ok_or_else(|| AppError::conflict("KF19 fleet head is not initialized"))?;
        if status.membership_epoch != expected_membership_epoch
            || status.inventory_sha256 != expected_inventory_sha256
        {
            return Err(AppError::conflict(
                "KF19 fleet changed since the operator reviewed the inventory digest",
            ));
        }
        self.authority
            .seal_legacy_bridge(
                authority_key,
                expected_membership_epoch,
                expected_inventory_sha256,
            )
            .await
    }
}
