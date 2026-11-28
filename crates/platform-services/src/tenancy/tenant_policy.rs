//! Tenant-specific policy rules and feature entitlement boundaries.

use kernel::error::AppError;
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Entitlement policy for a tenant.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantPolicy {
    pub tenant_id: TenantId,
    pub enabled_features: BTreeSet<String>,
    pub max_users: u32,
    pub storage_quota_bytes: u64,
}

impl TenantPolicy {
    pub fn new(tenant_id: TenantId) -> Self {
        Self {
            tenant_id,
            enabled_features: BTreeSet::new(),
            max_users: 50,
            storage_quota_bytes: 10 * 1024 * 1024 * 1024, // 10 GB default
        }
    }

    pub fn assert_feature_enabled(&self, feature: &str) -> Result<(), AppError> {
        if !self.enabled_features.contains(feature) {
            return Err(AppError::forbidden(format!(
                "Tenant is not entitled to feature: {feature}"
            )));
        }
        Ok(())
    }
}
