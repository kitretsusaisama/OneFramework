//! Enterprise Data Governance, Lineage Tracking, and Verifiable Deletion (P13.1).

use kernel::data::{DataAccessDecision, DataAccessRequest, DataClassification, DataResource};
use kernel::digest::ContentDigest;
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::RwLock;

/// Genesis hash for an empty data lineage chain.
pub const LINEAGE_GENESIS_HASH: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Debug, Error, PartialEq, Eq, Clone)]
pub enum DataGovernanceError {
    #[error("DATA_GOV_LEGAL_HOLD: Cannot delete resource '{0}' because an active legal hold is in effect")]
    LegalHoldActive(String),

    #[error("DATA_GOV_NOT_FOUND: Deletion request '{0}' was not found")]
    RequestNotFound(String),

    #[error("DATA_GOV_LINEAGE_BROKEN: Lineage hash mismatch for '{0}': expected {1}, got {2}")]
    LineageHashMismatch(String, String, String),

    #[error(
        "DATA_GOV_INVALID_STATE: Invalid deletion request state transition from {0:?} to {1:?}"
    )]
    InvalidStateTransition(DataDeletionStatus, DataDeletionStatus),
}

/// A cryptographically SHA-256 hash-chained data lineage record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataLineageRecord {
    pub sequence: u64,
    pub source_resource: String,
    pub source_tenant: TenantId,
    pub destination_resource: String,
    pub transformation_id: String,
    pub classification: DataClassification,
    pub timestamp_utc: String,
    pub prev_lineage_hash: String,
    pub lineage_hash: String,
}

impl DataLineageRecord {
    /// Computes the deterministic SHA-256 hash chaining to the previous lineage hash.
    pub fn compute_hash(
        prev_hash: &str,
        sequence: u64,
        source_tenant: &TenantId,
        source_resource: &str,
        destination_resource: &str,
        transformation_id: &str,
        classification: DataClassification,
        timestamp_utc: &str,
    ) -> String {
        let preimage = format!(
            "{prev_hash}:{sequence}:{source_tenant}:{source_resource}:{destination_resource}:{transformation_id}:{classification}:{timestamp_utc}"
        );
        ContentDigest::of_bytes(preimage.as_bytes()).to_hex()
    }
}

/// Retention and legal hold policy for a tenant's data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataRetentionPolicy {
    pub policy_id: String,
    pub tenant_id: TenantId,
    pub retention_days: u32,
    pub legal_hold: bool,
}

/// Status of a data deletion lifecycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DataDeletionStatus {
    Requested,
    Authorized,
    InProgress,
    VerifiedDeleted,
    BlockedByLegalHold,
    Failed(String),
}

/// A verifiable data deletion request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataDeletionRequest {
    pub request_id: String,
    pub tenant_id: TenantId,
    pub resource_id: String,
    pub status: DataDeletionStatus,
    pub requested_at_utc: String,
    pub completed_at_utc: Option<String>,
}

/// Thread-safe enterprise data governance engine.
#[derive(Clone, Default)]
pub struct DataGovernanceEngine {
    lineage_ledger: Arc<RwLock<HashMap<TenantId, Vec<DataLineageRecord>>>>,
    retention_policies: Arc<RwLock<HashMap<TenantId, Vec<DataRetentionPolicy>>>>,
    deletion_requests: Arc<RwLock<HashMap<String, DataDeletionRequest>>>,
}

impl DataGovernanceEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates data access against tenant boundaries, classification ceiling, and residency constraints.
    pub fn evaluate_access(
        &self,
        request: &DataAccessRequest,
        resource: &DataResource,
        max_permitted_classification: DataClassification,
    ) -> DataAccessDecision {
        // 1. Strict tenant boundary isolation
        if request.tenant_id != resource.tenant_id {
            return DataAccessDecision::deny(
                format!(
                    "Tenant boundary violation: caller belongs to tenant {}, resource belongs to {}",
                    request.tenant_id, resource.tenant_id
                ),
                max_permitted_classification,
            );
        }

        // 2. Classification ceiling check
        if resource.classification > max_permitted_classification {
            return DataAccessDecision::deny(
                format!(
                    "Classification ceiling violation: resource is {}, caller maximum clearance is {}",
                    resource.classification, max_permitted_classification
                ),
                max_permitted_classification,
            );
        }

        // 3. Geographic residency check if pinned
        if let (Some(required_region), Some(caller_region)) =
            (&resource.residency_region, &request.caller_region)
        {
            if required_region != caller_region {
                return DataAccessDecision::deny(
                    format!(
                        "Residency violation: resource pinned to {required_region}, caller located in {caller_region}"
                    ),
                    max_permitted_classification,
                );
            }
        }

        DataAccessDecision::allow(max_permitted_classification)
    }

    /// Appends a new lineage transformation record into the tenant's cryptographic lineage chain.
    pub async fn record_lineage(
        &self,
        tenant_id: TenantId,
        source_resource: impl Into<String>,
        destination_resource: impl Into<String>,
        transformation_id: impl Into<String>,
        classification: DataClassification,
        timestamp_utc: impl Into<String>,
    ) -> Result<DataLineageRecord, DataGovernanceError> {
        let mut lock = self.lineage_ledger.write().await;
        let chain = lock.entry(tenant_id).or_default();

        let sequence = chain.len() as u64 + 1;
        let prev_hash = match chain.last() {
            Some(last) => last.lineage_hash.clone(),
            None => LINEAGE_GENESIS_HASH.to_string(),
        };

        let src = source_resource.into();
        let dst = destination_resource.into();
        let xform = transformation_id.into();
        let ts = timestamp_utc.into();

        let lineage_hash = DataLineageRecord::compute_hash(
            &prev_hash,
            sequence,
            &tenant_id,
            &src,
            &dst,
            &xform,
            classification,
            &ts,
        );

        let record = DataLineageRecord {
            sequence,
            source_resource: src,
            source_tenant: tenant_id,
            destination_resource: dst,
            transformation_id: xform,
            classification,
            timestamp_utc: ts,
            prev_lineage_hash: prev_hash,
            lineage_hash,
        };

        chain.push(record.clone());
        Ok(record)
    }

    /// Registers a retention policy, including legal hold flags.
    pub async fn set_retention_policy(&self, policy: DataRetentionPolicy) {
        let mut lock = self.retention_policies.write().await;
        let policies = lock.entry(policy.tenant_id).or_default();
        policies.retain(|p| p.policy_id != policy.policy_id);
        policies.push(policy);
    }

    /// Submits a request for verifiable resource deletion, checking for active legal holds.
    pub async fn request_deletion(
        &self,
        request_id: impl Into<String>,
        tenant_id: TenantId,
        resource_id: impl Into<String>,
        timestamp_utc: impl Into<String>,
    ) -> Result<DataDeletionRequest, DataGovernanceError> {
        let req_id = request_id.into();
        let res_id = resource_id.into();

        // Check for active legal hold
        let pol_lock = self.retention_policies.read().await;
        if let Some(policies) = pol_lock.get(&tenant_id) {
            for policy in policies {
                if policy.legal_hold {
                    return Err(DataGovernanceError::LegalHoldActive(res_id));
                }
            }
        }

        let deletion_req = DataDeletionRequest {
            request_id: req_id.clone(),
            tenant_id,
            resource_id: res_id,
            status: DataDeletionStatus::Authorized,
            requested_at_utc: timestamp_utc.into(),
            completed_at_utc: None,
        };

        let mut del_lock = self.deletion_requests.write().await;
        del_lock.insert(req_id, deletion_req.clone());
        Ok(deletion_req)
    }

    /// Completes and verifies deletion of a resource, transitioning to VerifiedDeleted.
    pub async fn verify_deletion_completion(
        &self,
        request_id: &str,
        completed_at_utc: impl Into<String>,
    ) -> Result<DataDeletionRequest, DataGovernanceError> {
        let mut del_lock = self.deletion_requests.write().await;
        let req = del_lock
            .get_mut(request_id)
            .ok_or_else(|| DataGovernanceError::RequestNotFound(request_id.to_string()))?;

        if req.status != DataDeletionStatus::Authorized
            && req.status != DataDeletionStatus::InProgress
        {
            return Err(DataGovernanceError::InvalidStateTransition(
                req.status.clone(),
                DataDeletionStatus::VerifiedDeleted,
            ));
        }

        req.status = DataDeletionStatus::VerifiedDeleted;
        req.completed_at_utc = Some(completed_at_utc.into());
        Ok(req.clone())
    }

    /// Verifies the cryptographic integrity of a tenant's lineage chain.
    pub async fn verify_lineage_integrity(
        &self,
        tenant_id: TenantId,
    ) -> Result<bool, DataGovernanceError> {
        let lock = self.lineage_ledger.read().await;
        let chain = match lock.get(&tenant_id) {
            Some(c) => c,
            None => return Ok(true),
        };

        let mut expected_prev = LINEAGE_GENESIS_HASH.to_string();
        for record in chain {
            if record.prev_lineage_hash != expected_prev {
                return Err(DataGovernanceError::LineageHashMismatch(
                    record.source_resource.clone(),
                    expected_prev,
                    record.prev_lineage_hash.clone(),
                ));
            }

            let computed = DataLineageRecord::compute_hash(
                &record.prev_lineage_hash,
                record.sequence,
                &record.source_tenant,
                &record.source_resource,
                &record.destination_resource,
                &record.transformation_id,
                record.classification,
                &record.timestamp_utc,
            );

            if computed != record.lineage_hash {
                return Err(DataGovernanceError::LineageHashMismatch(
                    record.source_resource.clone(),
                    computed,
                    record.lineage_hash.clone(),
                ));
            }

            expected_prev = record.lineage_hash.clone();
        }

        Ok(true)
    }
}
