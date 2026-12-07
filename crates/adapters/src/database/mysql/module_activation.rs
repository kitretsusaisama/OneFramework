//! MySQL `ModuleActivation`: which modules a tenant has enabled.
//!
//! Reads the same `capability_grants` rows the authorization hydration query
//! reads — no second enablement table. MySQL has no RLS, so the tenant is an
//! explicit predicate on every branch instead of a session GUC.
//!
//! The table is membership-scoped, so the answer is the union over the tenant's
//! active memberships. Direct grants and role-derived grants both count.

use keel_contracts::module_activation::{module_capability, ModuleActivation};
use keel_foundation::{AppError, TenantId};
use sqlx::{mysql::MySqlPool, Row};
use std::collections::BTreeSet;

use super::bridge::block_on;

pub struct MySqlModuleActivation {
    pool: MySqlPool,
}

impl MySqlModuleActivation {
    pub fn new(pool: MySqlPool) -> Self {
        Self { pool }
    }
}

fn my(error: impl std::fmt::Display) -> AppError {
    AppError::persistence(format!("module activation: {error}"))
}

impl ModuleActivation for MySqlModuleActivation {
    fn enabled_modules(&self, tenant: TenantId) -> Result<BTreeSet<String>, AppError> {
        let pool = self.pool.clone();
        block_on(async move {
            let rows: Vec<sqlx::mysql::MySqlRow> = sqlx::query(
                "SELECT cg.capability
                 FROM capability_grants cg
                 JOIN memberships m
                   ON m.tenant_id = cg.tenant_id AND m.id = cg.membership_id AND m.status = 'active'
                 WHERE cg.tenant_id = ? AND cg.revoked_at IS NULL
                   AND (cg.expires_at IS NULL OR cg.expires_at > UTC_TIMESTAMP(6))
                   AND cg.capability LIKE 'module.%'
                 UNION
                 SELECT rc.capability
                 FROM memberships m
                 JOIN membership_role_assignments mra
                   ON mra.tenant_id = m.tenant_id AND mra.membership_id = m.id AND mra.revoked_at IS NULL
                   AND (mra.expires_at IS NULL OR mra.expires_at > UTC_TIMESTAMP(6))
                 JOIN authorization_roles r
                   ON r.tenant_id = mra.tenant_id AND r.id = mra.role_id AND r.is_active = TRUE
                 JOIN authorization_role_capabilities rc
                   ON rc.tenant_id = r.tenant_id AND rc.role_id = r.id AND rc.revoked_at IS NULL
                 WHERE m.tenant_id = ? AND m.status = 'active' AND rc.capability LIKE 'module.%'",
            )
            .bind(*tenant.as_uuid())
            .bind(*tenant.as_uuid())
            .fetch_all(&pool)
            .await
            .map_err(my)?;

            let mut modules = BTreeSet::new();
            for row in rows {
                let capability: String = row.try_get("capability").map_err(my)?;
                if let Some(module) = module_capability(&capability) {
                    modules.insert(module.to_string());
                }
            }
            Ok(modules)
        })
    }
}
