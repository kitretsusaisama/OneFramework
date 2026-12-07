//! PostgreSQL `ModuleActivation`: which modules a tenant has enabled.
//!
//! Reads the **same** `capability_grants` rows the authorization hydration
//! query reads — no second enablement table. A module `m` is enabled when the
//! tenant's active grants include `module.m`.
//!
//! The table is membership-scoped, so the answer is the union over the tenant's
//! active memberships. RLS is anchored by `kelson.tenant_id`, set here before
//! the read; without it the query would see nothing (the policy compares
//! `tenant_id = kelson_current_tenant()`).

use keel_contracts::module_activation::{module_capability, ModuleActivation};
use keel_foundation::{AppError, TenantId};
use sqlx::{postgres::PgPool, Row};
use std::collections::BTreeSet;

use super::bridge::block_on;

pub struct PgModuleActivation {
    pool: PgPool,
}

impl PgModuleActivation {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn pg(error: impl std::fmt::Display) -> AppError {
    AppError::persistence(format!("module activation: {error}"))
}

impl ModuleActivation for PgModuleActivation {
    fn enabled_modules(&self, tenant: TenantId) -> Result<BTreeSet<String>, AppError> {
        let pool = self.pool.clone();
        block_on(async move {
            let mut tx = pool.begin().await.map_err(pg)?;
            sqlx::query("SELECT set_config('kelson.tenant_id', $1, true)")
                .bind(tenant.to_string())
                .execute(&mut *tx)
                .await
                .map_err(pg)?;
            // Same active-grant predicates as `effective_authorization`: not
            // revoked, not expired, membership still active. Direct grants and
            // role-derived grants both count — a module enabled by either is on.
            let rows = sqlx::query(
                "SELECT cg.capability
                 FROM capability_grants cg
                 JOIN memberships m
                   ON m.tenant_id = cg.tenant_id AND m.id = cg.membership_id AND m.status = 'active'
                 WHERE cg.tenant_id = $1 AND cg.revoked_at IS NULL
                   AND (cg.expires_at IS NULL OR cg.expires_at > clock_timestamp())
                   AND cg.capability LIKE 'module.%'
                 UNION
                 SELECT rc.capability
                 FROM memberships m
                 JOIN membership_role_assignments mra
                   ON mra.tenant_id = m.tenant_id AND mra.membership_id = m.id AND mra.revoked_at IS NULL
                   AND (mra.expires_at IS NULL OR mra.expires_at > clock_timestamp())
                 JOIN authorization_roles r
                   ON r.tenant_id = mra.tenant_id AND r.id = mra.role_id AND r.is_active = TRUE
                 JOIN authorization_role_capabilities rc
                   ON rc.tenant_id = r.tenant_id AND rc.role_id = r.id AND rc.revoked_at IS NULL
                 WHERE m.tenant_id = $1 AND m.status = 'active' AND rc.capability LIKE 'module.%'",
            )
            .bind(*tenant.as_uuid())
            .fetch_all(&mut *tx)
            .await
            .map_err(pg)?;
            tx.commit().await.map_err(pg)?;

            let mut modules = BTreeSet::new();
            for row in rows {
                let capability: String = row.try_get("capability").map_err(pg)?;
                if let Some(module) = module_capability(&capability) {
                    modules.insert(module.to_string());
                }
            }
            Ok(modules)
        })
    }
}
