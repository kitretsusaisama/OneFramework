//! MySQL persistence for tenant-scoped role and capability grants.
//! Every query carries tenant_id because MySQL does not provide PostgreSQL RLS.

use eghil_foundation::{AppError, MembershipId, PrincipalId, TenantId};
use eghil_identity::authorization::{
    AuthorizationGrantStore, AuthorizationRole, DirectCapabilityGrant, EffectiveAuthorization,
    MembershipRoleAssignment, RoleCapabilityGrant,
};
use sha2::{Digest, Sha256};
use sqlx::{mysql::MySqlPool, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::bridge::block_on;

pub struct MySqlAuthorizationGrantStore {
    pool: MySqlPool,
}

impl MySqlAuthorizationGrantStore {
    pub fn new(pool: MySqlPool) -> Self {
        Self { pool }
    }
}

fn my(error: impl std::fmt::Display) -> AppError {
    AppError::persistence(format!("authorization grants: {error}"))
}

async fn append_audit(
    tx: &mut sqlx::Transaction<'_, sqlx::MySql>,
    tenant: TenantId,
    actor: PrincipalId,
    action: &str,
    subject_type: &str,
    subject_id: Uuid,
    payload: &serde_json::Value,
    metadata: &serde_json::Value,
) -> Result<(), AppError> {
    let encoded = serde_json::to_vec(payload).map_err(my)?;
    let digest = Sha256::digest(encoded);
    sqlx::query(
        "INSERT INTO authorization_audit_events (tenant_id,event_id,actor_id,action,subject_type,subject_id,payload_sha256,metadata) VALUES (?,?,?,?,?,?,?,?)",
    )
    .bind(tenant.0).bind(Uuid::now_v7()).bind(actor.0).bind(action)
    .bind(subject_type).bind(subject_id).bind(digest.as_slice()).bind(metadata)
    .execute(&mut **tx).await.map_err(my)?;
    Ok(())
}

async fn require_active_membership(
    tx: &mut sqlx::Transaction<'_, sqlx::MySql>,
    tenant: TenantId,
    membership: MembershipId,
) -> Result<(), AppError> {
    let row = sqlx::query("SELECT id FROM memberships WHERE tenant_id = ? AND id = ? AND status = 'active' FOR UPDATE")
        .bind(tenant.0).bind(membership.0).fetch_optional(&mut **tx).await.map_err(my)?;
    if row.is_none() {
        return Err(AppError::denied(
            "authorization mutation requires an active membership in the same tenant",
        ));
    }
    Ok(())
}

async fn require_active_actor_membership(
    tx: &mut sqlx::Transaction<'_, sqlx::MySql>,
    tenant: TenantId,
    actor: PrincipalId,
) -> Result<(), AppError> {
    let row = sqlx::query("SELECT id FROM memberships WHERE tenant_id = ? AND principal_id = ? AND status = 'active' FOR UPDATE")
        .bind(tenant.0).bind(actor.0).fetch_optional(&mut **tx).await.map_err(my)?;
    if row.is_none() {
        return Err(AppError::denied(
            "authorization mutation actor is not an active member of the target tenant",
        ));
    }
    Ok(())
}

async fn require_active_role(
    tx: &mut sqlx::Transaction<'_, sqlx::MySql>,
    tenant: TenantId,
    role_id: Uuid,
) -> Result<(), AppError> {
    let row = sqlx::query("SELECT id FROM authorization_roles WHERE tenant_id = ? AND id = ? AND is_active = TRUE FOR UPDATE")
        .bind(tenant.0).bind(role_id).fetch_optional(&mut **tx).await.map_err(my)?;
    if row.is_none() {
        return Err(AppError::denied(
            "authorization mutation requires an active role in the same tenant",
        ));
    }
    Ok(())
}

impl eghil_identity::authorization::AuthorizationRevisionReader for MySqlAuthorizationGrantStore {
    fn current_revision(&self) -> Result<u64, AppError> {
        let pool = self.pool.clone();
        block_on(async move {
            let value: i64 = sqlx::query("SELECT auth_rev FROM revisions WHERE id = 1")
                .fetch_one(&pool)
                .await
                .map_err(my)?
                .try_get("auth_rev")
                .map_err(my)?;
            u64::try_from(value)
                .map_err(|_| AppError::persistence("negative authorization revision in database"))
        })
    }
}

impl AuthorizationGrantStore for MySqlAuthorizationGrantStore {
    fn create_role(&self, role: AuthorizationRole) -> Result<AuthorizationRole, AppError> {
        role.validate()?;
        if !role.is_active {
            return Err(AppError::validation(
                "new authorization roles must be created active",
            ));
        }
        let pool = self.pool.clone();
        block_on(async move {
            let mut tx = pool.begin().await.map_err(my)?;
            let actor = role.created_by.ok_or_else(|| {
                AppError::denied("authorization role creation requires an authenticated actor")
            })?;
            require_active_actor_membership(&mut tx, role.tenant_id, actor).await?;
            let db_now: OffsetDateTime = sqlx::query_scalar("SELECT UTC_TIMESTAMP(6)")
                .fetch_one(&mut *tx)
                .await
                .map_err(my)?;
            let mut role = role;
            role.created_at = db_now;
            role.updated_at = db_now;
            let result = sqlx::query("INSERT INTO authorization_roles (tenant_id,id,role_key,display_name,created_by,is_active,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?)")
                .bind(role.tenant_id.0).bind(role.id).bind(&role.role_key).bind(&role.display_name)
                .bind(role.created_by.map(|id| id.0)).bind(role.is_active).bind(db_now).bind(db_now).execute(&mut *tx).await;
            match result {
                Ok(_) => {
                    let payload = serde_json::to_value(&role).map_err(my)?;
                    append_audit(
                        &mut tx,
                        role.tenant_id,
                        actor,
                        "role.created",
                        "authorization_role",
                        role.id,
                        &payload,
                        &serde_json::json!({}),
                    )
                    .await?;
                    tx.commit().await.map_err(my)?;
                    Ok(role)
                }
                Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("1062") => Err(
                    AppError::conflict("role key or id already exists in tenant"),
                ),
                Err(error) => Err(my(error)),
            }
        })
    }

    fn set_role_active(
        &self,
        tenant: TenantId,
        role_id: Uuid,
        active: bool,
        actor: PrincipalId,
    ) -> Result<(), AppError> {
        let pool = self.pool.clone();
        block_on(async move {
            let mut tx = pool.begin().await.map_err(my)?;
            require_active_actor_membership(&mut tx, tenant, actor).await?;
            let exists = sqlx::query(
                "SELECT id FROM authorization_roles WHERE tenant_id = ? AND id = ? FOR UPDATE",
            )
            .bind(tenant.0)
            .bind(role_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(my)?;
            if exists.is_none() {
                return Err(AppError::not_found("authorization role"));
            }
            let result = sqlx::query("UPDATE authorization_roles SET is_active = ?, updated_by = ?, updated_at = UTC_TIMESTAMP(6) WHERE tenant_id = ? AND id = ? AND is_active <> ?")
                .bind(active).bind(actor.0).bind(tenant.0).bind(role_id).bind(active).execute(&mut *tx).await.map_err(my)?;
            if result.rows_affected() == 1 {
                let payload = serde_json::json!({"tenant_id": tenant.to_string(), "role_id": role_id, "active": active, "actor_id": actor.to_string()});
                append_audit(
                    &mut tx,
                    tenant,
                    actor,
                    if active {
                        "role.activated"
                    } else {
                        "role.deactivated"
                    },
                    "authorization_role",
                    role_id,
                    &payload,
                    &serde_json::json!({"active": active}),
                )
                .await?;
            }
            tx.commit().await.map_err(my)
        })
    }

    fn grant_role_capability(&self, grant: RoleCapabilityGrant) -> Result<(), AppError> {
        grant.validate()?;
        if grant.revoked_at.is_some() {
            return Err(AppError::validation(
                "new role capability grant cannot start revoked",
            ));
        }
        let pool = self.pool.clone();
        block_on(async move {
            let mut tx = pool.begin().await.map_err(my)?;
            require_active_role(&mut tx, grant.tenant_id, grant.role_id).await?;
            let actor = grant.granted_by.ok_or_else(|| {
                AppError::denied("role capability grant requires an authenticated actor")
            })?;
            require_active_actor_membership(&mut tx, grant.tenant_id, actor).await?;
            let db_now: OffsetDateTime = sqlx::query_scalar("SELECT UTC_TIMESTAMP(6)")
                .fetch_one(&mut *tx)
                .await
                .map_err(my)?;
            let mut grant = grant;
            grant.created_at = db_now;
            let result = sqlx::query("INSERT INTO authorization_role_capabilities (tenant_id,id,role_id,capability,granted_by,conditions,created_at) VALUES (?,?,?,?,?,?,?)")
                .bind(grant.tenant_id.0).bind(grant.id).bind(grant.role_id).bind(&grant.capability)
                .bind(grant.granted_by.map(|id| id.0)).bind(&grant.conditions).bind(db_now).execute(&mut *tx).await;
            match result {
                Ok(_) => {
                    let payload = serde_json::to_value(&grant).map_err(my)?;
                    append_audit(
                        &mut tx,
                        grant.tenant_id,
                        actor,
                        "role_capability.granted",
                        "authorization_role_capability",
                        grant.id,
                        &payload,
                        &serde_json::json!({}),
                    )
                    .await?;
                    tx.commit().await.map_err(my)
                }
                Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("1062") => {
                    Err(AppError::conflict("active role capability already exists"))
                }
                Err(error) => Err(my(error)),
            }
        })
    }

    fn assign_role(
        &self,
        assignment: MembershipRoleAssignment,
    ) -> Result<MembershipRoleAssignment, AppError> {
        assignment.validate()?;
        if assignment.revoked_at.is_some() {
            return Err(AppError::validation(
                "new role assignment cannot start revoked",
            ));
        }
        let pool = self.pool.clone();
        block_on(async move {
            let mut tx = pool.begin().await.map_err(my)?;
            require_active_membership(&mut tx, assignment.tenant_id, assignment.membership_id)
                .await?;
            require_active_role(&mut tx, assignment.tenant_id, assignment.role_id).await?;
            let actor = assignment.assigned_by.ok_or_else(|| {
                AppError::denied("role assignment requires an authenticated actor")
            })?;
            require_active_actor_membership(&mut tx, assignment.tenant_id, actor).await?;
            let db_now: OffsetDateTime = sqlx::query_scalar("SELECT UTC_TIMESTAMP(6)")
                .fetch_one(&mut *tx)
                .await
                .map_err(my)?;
            if assignment.expires_at.is_some_and(|expiry| expiry <= db_now) {
                return Err(AppError::validation(
                    "role assignment expiry must be after database time",
                ));
            }
            let mut assignment = assignment;
            assignment.assigned_at = db_now;
            let result = sqlx::query("INSERT INTO membership_role_assignments (tenant_id,id,membership_id,role_id,assigned_by,assigned_at,expires_at) VALUES (?,?,?,?,?,?,?)")
                .bind(assignment.tenant_id.0).bind(assignment.id).bind(assignment.membership_id.0)
                .bind(assignment.role_id).bind(assignment.assigned_by.map(|id| id.0))
                .bind(db_now).bind(assignment.expires_at).execute(&mut *tx).await;
            match result {
                Ok(_) => {
                    let payload = serde_json::to_value(&assignment).map_err(my)?;
                    append_audit(
                        &mut tx,
                        assignment.tenant_id,
                        actor,
                        "role.assigned",
                        "membership_role_assignment",
                        assignment.id,
                        &payload,
                        &serde_json::json!({}),
                    )
                    .await?;
                    tx.commit().await.map_err(my)?;
                    Ok(assignment)
                }
                Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("1062") => Err(
                    AppError::conflict("active membership role assignment already exists"),
                ),
                Err(error) => Err(my(error)),
            }
        })
    }

    fn revoke_role_capability(
        &self,
        tenant: TenantId,
        grant_id: Uuid,
        actor: PrincipalId,
        reason: &str,
    ) -> Result<bool, AppError> {
        eghil_identity::authorization::validate_revocation_reason(reason)?;
        let pool = self.pool.clone();
        let reason = reason.trim().to_owned();
        block_on(async move {
            let mut tx = pool.begin().await.map_err(my)?;
            require_active_actor_membership(&mut tx, tenant, actor).await?;
            let now: OffsetDateTime = sqlx::query_scalar("SELECT UTC_TIMESTAMP(6)")
                .fetch_one(&mut *tx)
                .await
                .map_err(my)?;
            let result = sqlx::query("UPDATE authorization_role_capabilities SET revoked_at = ?, revoked_by = ?, revocation_reason = ? WHERE tenant_id = ? AND id = ? AND revoked_at IS NULL")
                .bind(now).bind(actor.0).bind(reason.trim()).bind(tenant.0).bind(grant_id).execute(&mut *tx).await.map_err(my)?;
            if result.rows_affected() == 1 {
                let payload = serde_json::json!({"tenant_id": tenant.to_string(), "grant_id": grant_id, "actor_id": actor.to_string(), "revoked_at": now, "reason": reason.trim()});
                append_audit(
                    &mut tx,
                    tenant,
                    actor,
                    "role_capability.revoked",
                    "authorization_role_capability",
                    grant_id,
                    &payload,
                    &serde_json::json!({"reason": reason.trim()}),
                )
                .await?;
            }
            tx.commit().await.map_err(my)?;
            Ok(result.rows_affected() == 1)
        })
    }

    fn revoke_role_assignment(
        &self,
        tenant: TenantId,
        assignment_id: Uuid,
        actor: PrincipalId,
        reason: &str,
    ) -> Result<bool, AppError> {
        eghil_identity::authorization::validate_revocation_reason(reason)?;
        let pool = self.pool.clone();
        let reason = reason.trim().to_owned();
        block_on(async move {
            let mut tx = pool.begin().await.map_err(my)?;
            require_active_actor_membership(&mut tx, tenant, actor).await?;
            let row = sqlx::query("SELECT revoked_at FROM membership_role_assignments WHERE tenant_id = ? AND id = ? FOR UPDATE")
                .bind(tenant.0).bind(assignment_id).fetch_optional(&mut *tx).await.map_err(my)?;
            let Some(row) = row else {
                tx.commit().await.map_err(my)?;
                return Ok(false);
            };
            let revoked_at: Option<OffsetDateTime> = row.try_get("revoked_at").map_err(my)?;
            if revoked_at.is_some() {
                tx.commit().await.map_err(my)?;
                return Ok(false);
            }
            let now: OffsetDateTime = sqlx::query_scalar("SELECT UTC_TIMESTAMP(6)")
                .fetch_one(&mut *tx)
                .await
                .map_err(my)?;
            sqlx::query("UPDATE membership_role_assignments SET revoked_at = ?, revoked_by = ?, revocation_reason = ? WHERE tenant_id = ? AND id = ? AND revoked_at IS NULL")
                .bind(now).bind(actor.0).bind(reason.trim()).bind(tenant.0).bind(assignment_id).execute(&mut *tx).await.map_err(my)?;
            let payload = serde_json::json!({"tenant_id": tenant.to_string(), "assignment_id": assignment_id, "actor_id": actor.to_string(), "revoked_at": now, "reason": reason.trim()});
            append_audit(
                &mut tx,
                tenant,
                actor,
                "role_assignment.revoked",
                "membership_role_assignment",
                assignment_id,
                &payload,
                &serde_json::json!({"reason": reason.trim()}),
            )
            .await?;
            tx.commit().await.map_err(my)?;
            Ok(true)
        })
    }

    fn grant_capability(
        &self,
        grant: DirectCapabilityGrant,
    ) -> Result<DirectCapabilityGrant, AppError> {
        grant.validate()?;
        if grant.revoked_at.is_some() {
            return Err(AppError::validation(
                "new direct capability grant cannot start revoked",
            ));
        }
        let pool = self.pool.clone();
        block_on(async move {
            let mut tx = pool.begin().await.map_err(my)?;
            require_active_membership(&mut tx, grant.tenant_id, grant.membership_id).await?;
            let actor = grant.granted_by.ok_or_else(|| {
                AppError::denied("direct capability grant requires an authenticated actor")
            })?;
            require_active_actor_membership(&mut tx, grant.tenant_id, actor).await?;
            let db_now: OffsetDateTime = sqlx::query_scalar("SELECT UTC_TIMESTAMP(6)")
                .fetch_one(&mut *tx)
                .await
                .map_err(my)?;
            if grant.expires_at.is_some_and(|expiry| expiry <= db_now) {
                return Err(AppError::validation(
                    "capability grant expiry must be after database time",
                ));
            }
            let mut grant = grant;
            grant.granted_at = db_now;
            let result = sqlx::query("INSERT INTO capability_grants (id,tenant_id,membership_id,capability,conditions,granted_by,granted_at,expires_at) VALUES (?,?,?,?,?,?,?,?)")
                .bind(grant.id).bind(grant.tenant_id.0).bind(grant.membership_id.0).bind(&grant.capability)
                .bind(&grant.conditions).bind(grant.granted_by.map(|id| id.0)).bind(db_now).bind(grant.expires_at)
                .execute(&mut *tx).await;
            match result {
                Ok(_) => {
                    let payload = serde_json::to_value(&grant).map_err(my)?;
                    append_audit(
                        &mut tx,
                        grant.tenant_id,
                        actor,
                        "capability.granted",
                        "capability_grant",
                        grant.id,
                        &payload,
                        &serde_json::json!({}),
                    )
                    .await?;
                    tx.commit().await.map_err(my)?;
                    Ok(grant)
                }
                Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("1062") => {
                    Err(AppError::conflict("capability grant id already exists"))
                }
                Err(error) => Err(my(error)),
            }
        })
    }

    fn revoke_capability(
        &self,
        tenant: TenantId,
        grant_id: Uuid,
        actor: PrincipalId,
        reason: &str,
    ) -> Result<bool, AppError> {
        eghil_identity::authorization::validate_revocation_reason(reason)?;
        let pool = self.pool.clone();
        let reason = reason.trim().to_owned();
        block_on(async move {
            let mut tx = pool.begin().await.map_err(my)?;
            require_active_actor_membership(&mut tx, tenant, actor).await?;
            let row = sqlx::query("SELECT revoked_at FROM capability_grants WHERE tenant_id = ? AND id = ? FOR UPDATE")
                .bind(tenant.0).bind(grant_id).fetch_optional(&mut *tx).await.map_err(my)?;
            let Some(row) = row else {
                tx.commit().await.map_err(my)?;
                return Ok(false);
            };
            let revoked_at: Option<OffsetDateTime> = row.try_get("revoked_at").map_err(my)?;
            if revoked_at.is_some() {
                tx.commit().await.map_err(my)?;
                return Ok(false);
            }
            let now: OffsetDateTime = sqlx::query_scalar("SELECT UTC_TIMESTAMP(6)")
                .fetch_one(&mut *tx)
                .await
                .map_err(my)?;
            sqlx::query("UPDATE capability_grants SET revoked_at = ?, revoked_by = ?, revocation_reason = ? WHERE tenant_id = ? AND id = ? AND revoked_at IS NULL")
                .bind(now).bind(actor.0).bind(reason.trim()).bind(tenant.0).bind(grant_id).execute(&mut *tx).await.map_err(my)?;
            let payload = serde_json::json!({"tenant_id": tenant.to_string(), "grant_id": grant_id, "actor_id": actor.to_string(), "revoked_at": now, "reason": reason.trim()});
            append_audit(
                &mut tx,
                tenant,
                actor,
                "capability.revoked",
                "capability_grant",
                grant_id,
                &payload,
                &serde_json::json!({"reason": reason.trim()}),
            )
            .await?;
            tx.commit().await.map_err(my)?;
            Ok(true)
        })
    }

    fn hydrate(
        &self,
        tenant: TenantId,
        membership: MembershipId,
    ) -> Result<EffectiveAuthorization, AppError> {
        let pool = self.pool.clone();
        block_on(async move {
            let mut tx = pool.begin().await.map_err(my)?;
            let active = sqlx::query(
                "SELECT id FROM memberships WHERE tenant_id = ? AND id = ? AND status = 'active'",
            )
            .bind(tenant.0)
            .bind(membership.0)
            .fetch_optional(&mut *tx)
            .await
            .map_err(my)?;
            if active.is_none() {
                return Err(AppError::denied(
                    "authorization hydration requires active membership",
                ));
            }
            let rows = sqlx::query(
                "SELECT capability, conditions, expires_at FROM capability_grants
                 WHERE tenant_id = ? AND membership_id = ? AND revoked_at IS NULL
                   AND (expires_at IS NULL OR expires_at > UTC_TIMESTAMP(6))
                 UNION ALL
                 SELECT rc.capability, rc.conditions, mra.expires_at
                 FROM membership_role_assignments mra
                 JOIN authorization_roles r ON r.tenant_id = mra.tenant_id AND r.id = mra.role_id AND r.is_active = TRUE
                 JOIN authorization_role_capabilities rc ON rc.tenant_id = r.tenant_id AND rc.role_id = r.id AND rc.revoked_at IS NULL
                 WHERE mra.tenant_id = ? AND mra.membership_id = ? AND mra.revoked_at IS NULL
                   AND (mra.expires_at IS NULL OR mra.expires_at > UTC_TIMESTAMP(6))",
            )
            .bind(tenant.0).bind(membership.0).bind(tenant.0).bind(membership.0)
            .fetch_all(&mut *tx).await.map_err(my)?;
            let mut result = EffectiveAuthorization::default();
            for row in rows {
                let capability: String = row.try_get("capability").map_err(my)?;
                let conditions: serde_json::Value = row.try_get("conditions").map_err(my)?;
                result
                    .capabilities
                    .entry(capability)
                    .or_default()
                    .push(conditions.as_array().cloned().unwrap_or_default());
                let expiry: Option<OffsetDateTime> = row.try_get("expires_at").map_err(my)?;
                if let Some(expiry) = expiry {
                    if result.next_expiry.is_none_or(|current| expiry < current) {
                        result.next_expiry = Some(expiry);
                    }
                }
            }
            let scopes = sqlx::query(
                "SELECT DISTINCT n.path FROM scope_grants sg JOIN scope_nodes n
                 ON n.tenant_id = sg.tenant_id AND n.id = sg.node_id
                 WHERE sg.tenant_id = ? AND sg.membership_id = ? ORDER BY n.path",
            )
            .bind(tenant.0)
            .bind(membership.0)
            .fetch_all(&mut *tx)
            .await
            .map_err(my)?;
            for row in scopes {
                result.scope_paths.insert(row.try_get("path").map_err(my)?);
            }
            let revision: i64 = sqlx::query("SELECT auth_rev FROM revisions WHERE id = 1")
                .fetch_one(&mut *tx)
                .await
                .map_err(my)?
                .try_get("auth_rev")
                .map_err(my)?;
            result.authorization_revision = u64::try_from(revision).map_err(|_| {
                AppError::persistence("negative authorization revision in database")
            })?;
            tx.commit().await.map_err(my)?;
            Ok(result)
        })
    }
}
