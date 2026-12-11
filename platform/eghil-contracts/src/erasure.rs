//! GDPR Art.17 erasure port (`P4.3.4`).
//!
//! `ErasurePort` abstracts tenant-scoped subject erasure so `eghil-contracts`
//! owns the contract while database adapters implement it (or explicitly
//! declare `erasure = false`).

use eghil_foundation::{AppError, BoxFuture, PrincipalId, TenantId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What one erasure run removed, per surface. Every count is rows DELETED;
/// a second run reports zeros (idempotent).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErasureReport {
    pub appointments: u64,
    pub consents: u64,
    pub consent_records: u64,
    pub notifications: u64,
    pub outbox: u64,
    pub jobs: u64,
    /// The audit row this run appended (evidence of the request).
    pub audit_id: Uuid,
}

impl ErasureReport {
    /// Total data rows removed (the audit row is not data).
    pub fn total(&self) -> u64 {
        self.appointments
            + self.consents
            + self.consent_records
            + self.notifications
            + self.outbox
            + self.jobs
    }
}

/// Port for tenant-scoped GDPR Art.17 subject erasure.
pub trait ErasurePort: Send + Sync {
    fn erase(
        &self,
        tenant: TenantId,
        subject: PrincipalId,
    ) -> BoxFuture<'_, Result<ErasureReport, AppError>>;
}
