//! Healthcare and high-assurance tamper-evident audit chain (MNC-021, HIPAA §164.312(b)).
//!
//! Provides cryptographic SHA-256 hash-chained immutable audit records for both
//! mutations and sensitive read queries. Verifies integrity against tampering and
//! guarantees fail-closed read operations.

use kernel::digest::ContentDigest;
use kernel::error::{AppError, ErrorCategory};
use kernel::identity::{PrincipalId, TenantId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

/// Genesis hash for an empty tenant audit chain (64 hex zeroes).
pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Categorical actions subject to high-assurance audit logging.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuditAction {
    Read,
    Create,
    Update,
    Delete,
    Export,
    PrivilegeEscalate,
}

/// An immutable, cryptographically chained audit log entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditRecord {
    pub sequence: u64,
    pub tenant_id: TenantId,
    pub principal_id: PrincipalId,
    pub action: AuditAction,
    pub resource_type: String,
    pub resource_id: String,
    pub timestamp: SystemTime,
    pub payload_hash: String,
    pub prev_record_hash: String,
    pub record_hash: String,
}

impl AuditRecord {
    /// Computes the deterministic SHA-256 hash of this record chained to the previous record hash.
    pub fn compute_hash(
        prev_record_hash: &str,
        sequence: u64,
        tenant_id: &TenantId,
        principal_id: &PrincipalId,
        action: &AuditAction,
        resource_type: &str,
        resource_id: &str,
        timestamp: SystemTime,
        payload_hash: &str,
    ) -> String {
        let ts_nanos = timestamp
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();

        let preimage = format!(
            "{prev_record_hash}:{sequence}:{tenant_id}:{principal_id}:{action:?}:{resource_type}:{resource_id}:{ts_nanos}:{payload_hash}"
        );
        ContentDigest::of_bytes(preimage.as_bytes()).to_hex()
    }
}

/// Thread-safe in-memory or persisted tamper-evident audit ledger partitioned by tenant.
#[derive(Clone, Default)]
pub struct AuditChainLedger {
    chains: Arc<RwLock<HashMap<TenantId, Vec<AuditRecord>>>>,
}

impl AuditChainLedger {
    pub fn new() -> Self {
        Self {
            chains: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Appends a new audit record to the tenant's cryptographic chain.
    pub async fn append(
        &self,
        tenant_id: TenantId,
        principal_id: PrincipalId,
        action: AuditAction,
        resource_type: impl Into<String>,
        resource_id: impl Into<String>,
        payload_bytes: &[u8],
    ) -> Result<AuditRecord, AppError> {
        let payload_hash = ContentDigest::of_bytes(payload_bytes).to_hex();

        let mut lock = self.chains.write().await;
        let chain = lock.entry(tenant_id).or_default();

        let sequence = chain.len() as u64 + 1;
        let prev_record_hash = chain
            .last()
            .map(|r| r.record_hash.clone())
            .unwrap_or_else(|| GENESIS_HASH.to_string());

        let now = SystemTime::now();
        let res_type = resource_type.into();
        let res_id = resource_id.into();

        let record_hash = AuditRecord::compute_hash(
            &prev_record_hash,
            sequence,
            &tenant_id,
            &principal_id,
            &action,
            &res_type,
            &res_id,
            now,
            &payload_hash,
        );

        let record = AuditRecord {
            sequence,
            tenant_id,
            principal_id,
            action,
            resource_type: res_type,
            resource_id: res_id,
            timestamp: now,
            payload_hash,
            prev_record_hash,
            record_hash,
        };

        chain.push(record.clone());
        Ok(record)
    }

    /// Verifies the cryptographic chain integrity for a tenant.
    ///
    /// Traverses from sequence 1 through the tip, verifying that:
    /// 1. Each record's `prev_record_hash` matches the preceding record's `record_hash`.
    /// 2. Each record's own `record_hash` recomputes identically.
    ///
    /// Returns the total count of verified records, or an error if any tampering is detected.
    pub async fn verify_chain_integrity(&self, tenant_id: TenantId) -> Result<usize, AppError> {
        let lock = self.chains.read().await;
        let chain = match lock.get(&tenant_id) {
            Some(c) => c,
            None => return Ok(0),
        };

        let mut expected_prev = GENESIS_HASH.to_string();

        for (idx, record) in chain.iter().enumerate() {
            let expected_seq = (idx as u64) + 1;
            if record.sequence != expected_seq {
                return Err(AppError::new(
                    "AUDIT_TAMPER_DETECTED",
                    format!(
                        "Audit sequence broken at index {idx}: expected {expected_seq}, found {}",
                        record.sequence
                    ),
                    ErrorCategory::Internal,
                ));
            }

            if record.prev_record_hash != expected_prev {
                return Err(AppError::new(
                    "AUDIT_TAMPER_DETECTED",
                    format!(
                        "Audit prev_hash mismatch at sequence {}: expected {expected_prev}, found {}",
                        record.sequence, record.prev_record_hash
                    ),
                    ErrorCategory::Internal,
                ));
            }

            let recomputed_hash = AuditRecord::compute_hash(
                &record.prev_record_hash,
                record.sequence,
                &record.tenant_id,
                &record.principal_id,
                &record.action,
                &record.resource_type,
                &record.resource_id,
                record.timestamp,
                &record.payload_hash,
            );

            if record.record_hash != recomputed_hash {
                return Err(AppError::new(
                    "AUDIT_TAMPER_DETECTED",
                    format!(
                        "Audit content hash mismatch at sequence {}: expected {}, recomputed {}",
                        record.sequence, record.record_hash, recomputed_hash
                    ),
                    ErrorCategory::Internal,
                ));
            }

            expected_prev = record.record_hash.clone();
        }

        Ok(chain.len())
    }

    /// Executes a sensitive read access in a fail-closed manner (HIPAA §164.312(b)).
    ///
    /// An immutable audit record is committed *before* the sensitive read closure
    /// returns data. If the audit trail recording fails, the entire operation is aborted
    /// and sensitive records are never revealed.
    pub async fn record_read_access_fail_closed<F, R>(
        &self,
        tenant_id: TenantId,
        principal_id: PrincipalId,
        resource_type: impl Into<String>,
        resource_id: impl Into<String>,
        read_op: F,
    ) -> Result<R, AppError>
    where
        F: FnOnce() -> Result<R, AppError>,
    {
        let res_type = resource_type.into();
        let res_id = resource_id.into();

        // Commit audit trail entry first
        self.append(
            tenant_id,
            principal_id,
            AuditAction::Read,
            &res_type,
            &res_id,
            format!("READ_ACCESS:{res_type}:{res_id}").as_bytes(),
        )
        .await?;

        // Perform actual read
        read_op()
    }

    /// Retrieves all audit records for a given tenant.
    pub async fn get_tenant_records(&self, tenant_id: TenantId) -> Vec<AuditRecord> {
        let lock = self.chains.read().await;
        lock.get(&tenant_id).cloned().unwrap_or_default()
    }
}
