//! Tenant kill-switch and isolation failsafe (MNC-054, TEN-004, DoS-001).
//!
//! Provides immediate runtime freezing of rogue, compromised, or delinquent tenants,
//! blocking edge requests, database pool queries, and background tasks before consuming
//! any computational resources.

use kernel::error::{AppError, ErrorCategory};
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::SystemTime;
use tokio::sync::RwLock;

/// Operational lifecycle status of a tenant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TenantStatus {
    Active,
    Suspended {
        reason: String,
        suspended_at: SystemTime,
    },
    Terminated {
        terminated_at: SystemTime,
    },
}

impl Default for TenantStatus {
    fn default() -> Self {
        TenantStatus::Active
    }
}

/// Thread-safe registry governing tenant kill-switch status across the cluster.
#[derive(Clone, Default)]
pub struct TenantKillSwitchRegistry {
    statuses: Arc<RwLock<HashMap<TenantId, TenantStatus>>>,
}

impl TenantKillSwitchRegistry {
    pub fn new() -> Self {
        Self {
            statuses: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Sets the operational status for a tenant.
    pub async fn set_status(&self, tenant_id: TenantId, status: TenantStatus) {
        let mut lock = self.statuses.write().await;
        lock.insert(tenant_id, status);
    }

    /// Suspends a tenant with an explicit audit reason.
    pub async fn suspend_tenant(&self, tenant_id: TenantId, reason: impl Into<String>) {
        self.set_status(
            tenant_id,
            TenantStatus::Suspended {
                reason: reason.into(),
                suspended_at: SystemTime::now(),
            },
        )
        .await;
    }

    /// Permanently terminates a tenant.
    pub async fn terminate_tenant(&self, tenant_id: TenantId) {
        self.set_status(
            tenant_id,
            TenantStatus::Terminated {
                terminated_at: SystemTime::now(),
            },
        )
        .await;
    }

    /// Reactivates a suspended tenant back to Active state.
    pub async fn reactivate_tenant(&self, tenant_id: TenantId) {
        self.set_status(tenant_id, TenantStatus::Active).await;
    }

    /// Retrieves the current operational status of a tenant (defaults to Active).
    pub async fn get_status(&self, tenant_id: TenantId) -> TenantStatus {
        let lock = self.statuses.read().await;
        lock.get(&tenant_id)
            .cloned()
            .unwrap_or(TenantStatus::Active)
    }

    /// Asserts that a tenant is Active.
    ///
    /// Fails immediately with a 403 Forbidden / PermissionDenied error if suspended
    /// or terminated, stopping execution at the outer boundary.
    pub async fn assert_tenant_active(&self, tenant_id: TenantId) -> Result<(), AppError> {
        let status = self.get_status(tenant_id).await;
        match status {
            TenantStatus::Active => Ok(()),
            TenantStatus::Suspended { reason, .. } => Err(AppError::new(
                "TENANT_FROZEN",
                format!("Tenant {tenant_id} is frozen/suspended: {reason}"),
                ErrorCategory::Authorization,
            )),
            TenantStatus::Terminated { .. } => Err(AppError::new(
                "TENANT_TERMINATED",
                format!("Tenant {tenant_id} is permanently terminated"),
                ErrorCategory::Authorization,
            )),
        }
    }
}
