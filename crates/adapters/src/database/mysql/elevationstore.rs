//! Durable MySQL support-elevation repository. All state writes use one InnoDB
//! transaction and a lease row lock; MySQL stores validated scope paths as a
//! comma-delimited string because the legacy schema predates a JSON array.

use eghil_elevation::{
    validate_elevation_operation, validate_elevation_revocation_operation,
    DurableElevationRepository, ElevationLease, GrantElevationCommand, RevokeElevationCommand,
};
use eghil_foundation::{AppError, LeaseId, PrincipalId, TenantId};
use sqlx::{mysql::MySqlPool, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::super::tenant_lifecycle::payload_hash;

#[derive(Clone)]
pub struct MySqlElevationRepository {
    pool: MySqlPool,
}

impl MySqlElevationRepository {
    pub fn new(pool: MySqlPool) -> Self {
        Self { pool }
    }
}

fn my(error: impl std::fmt::Display) -> AppError {
    AppError::persistence(format!("mysql elevation repository: {error}"))
}

fn decode_lease(row: &sqlx::mysql::MySqlRow) -> Result<ElevationLease, AppError> {
    let scopes: String = row.try_get("scope_paths").map_err(my)?;
    let scope_paths = if scopes.is_empty() {
        Vec::new()
    } else {
        scopes.split(',').map(str::to_string).collect()
    };
    Ok(ElevationLease {
        id: LeaseId::from_uuid(row.try_get("id").map_err(my)?),
        operator: PrincipalId::from_uuid(row.try_get("operator").map_err(my)?),
        target_tenant: TenantId::from_uuid(row.try_get("target_tenant").map_err(my)?),
        capability: row.try_get("capability").map_err(my)?,
        scope_paths,
        reason: row.try_get("reason").map_err(my)?,
        approver: PrincipalId::from_uuid(row.try_get("approver").map_err(my)?),
        read_only: row.try_get("read_only").map_err(my)?,
        granted_at: row.try_get("granted_at").map_err(my)?,
        expires_at: row.try_get("expires_at").map_err(my)?,
        revoked_at: row.try_get("revoked_at").map_err(my)?,
    })
}

impl DurableElevationRepository for MySqlElevationRepository {
    async fn grant_durable(
        &self,
        mut command: GrantElevationCommand,
    ) -> Result<ElevationLease, AppError> {
        validate_elevation_operation(&command.operation_key, &command.lease.reason, command.actor)?;
        if command.actor != command.lease.operator {
            return Err(AppError::validation(
                "grant actor must equal the elevation lease operator",
            ));
        }
        let mut tx = self.pool.begin().await.map_err(my)?;
        let tenant_exists: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM tenants WHERE id=? FOR UPDATE")
                .bind(*command.lease.target_tenant.as_uuid())
                .fetch_optional(&mut *tx)
                .await
                .map_err(my)?;
        if tenant_exists.is_none() {
            return Err(AppError::validation("target tenant does not exist"));
        }
        let now: OffsetDateTime = sqlx::query_scalar("SELECT UTC_TIMESTAMP(6)")
            .fetch_one(&mut *tx)
            .await
            .map_err(my)?;
        command.lease.granted_at = now;
        command.lease.validate(now)?;
        let scopes = command.lease.scope_paths.join(",");
        let digest = payload_hash(&serde_json::json!({
            "lease_id": command.lease.id,
            "operator": command.lease.operator,
            "target_tenant": command.lease.target_tenant,
            "capability": command.lease.capability,
            "scope_paths": command.lease.scope_paths,
            "reason": command.lease.reason,
            "approver": command.lease.approver,
            "read_only": command.lease.read_only,
            "expires_at": command.lease.expires_at,
            "actor": command.actor,
            "operation_key": command.operation_key,
        }))
        .map_err(my)?;
        let existing_event = sqlx::query(
            "SELECT request_hash FROM elevation_lease_events WHERE lease_id=? AND operation_key=?",
        )
        .bind(*command.lease.id.as_uuid())
        .bind(&command.operation_key)
        .fetch_optional(&mut *tx)
        .await
        .map_err(my)?;
        if let Some(event) = existing_event {
            let stored: Vec<u8> = event.try_get("request_hash").map_err(my)?;
            if stored != digest {
                return Err(AppError::validation(
                    "elevation operation key reused with different grant",
                ));
            }
            let row = sqlx::query("SELECT * FROM elevation_leases WHERE id=?")
                .bind(*command.lease.id.as_uuid())
                .fetch_one(&mut *tx)
                .await
                .map_err(my)?;
            let lease = decode_lease(&row)?;
            tx.commit().await.map_err(my)?;
            return Ok(lease);
        }
        let already: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM elevation_leases WHERE id=?)")
                .bind(*command.lease.id.as_uuid())
                .fetch_one(&mut *tx)
                .await
                .map_err(my)?;
        if already {
            return Err(AppError::validation("elevation lease id already exists"));
        }
        sqlx::query(
            "INSERT INTO elevation_leases
             (id,operator,target_tenant,capability,scope_paths,reason,approver,read_only,granted_at,expires_at)
             VALUES (?,?,?,?,?,?,?,?,?,?)"
        )
        .bind(*command.lease.id.as_uuid()).bind(*command.lease.operator.as_uuid())
        .bind(*command.lease.target_tenant.as_uuid()).bind(&command.lease.capability)
        .bind(&scopes).bind(&command.lease.reason).bind(*command.lease.approver.as_uuid())
        .bind(command.lease.read_only).bind(command.lease.granted_at).bind(command.lease.expires_at)
        .execute(&mut *tx).await.map_err(my)?;
        sqlx::query(
            "INSERT INTO elevation_lease_events
             (lease_id,event_id,target_tenant,actor_principal_id,action,reason,operation_key,request_hash)
             VALUES (?,?,?,?,'granted',?,?,?)"
        )
        .bind(*command.lease.id.as_uuid()).bind(Uuid::now_v7())
        .bind(*command.lease.target_tenant.as_uuid()).bind(*command.actor.as_uuid())
        .bind(&command.lease.reason).bind(&command.operation_key).bind(&digest)
        .execute(&mut *tx).await.map_err(my)?;
        tx.commit().await.map_err(my)?;
        Ok(command.lease)
    }

    async fn active_lease_durable(
        &self,
        operator: PrincipalId,
        tenant: TenantId,
        capability: &str,
    ) -> Result<Option<ElevationLease>, AppError> {
        if capability.is_empty()
            || capability.len() > 128
            || capability.chars().any(char::is_control)
        {
            return Err(AppError::validation("invalid elevation capability lookup"));
        }
        let row = sqlx::query(
            "SELECT *, UTC_TIMESTAMP(6) AS db_now FROM elevation_leases WHERE operator=? AND target_tenant=? AND capability=?
             AND revoked_at IS NULL AND expires_at > UTC_TIMESTAMP(6)
             ORDER BY granted_at DESC,id DESC LIMIT 1"
        )
        .bind(*operator.as_uuid()).bind(*tenant.as_uuid()).bind(capability)
        .fetch_optional(&self.pool).await.map_err(my)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let lease = decode_lease(&row)?;
        let db_now: OffsetDateTime = row.try_get("db_now").map_err(my)?;
        lease.validate(db_now)?;
        Ok(Some(lease))
    }

    async fn authorize_resource_durable(
        &self,
        operator: PrincipalId,
        tenant: TenantId,
        capability: &str,
        resource_path: Option<&str>,
        is_write: bool,
    ) -> Result<ElevationLease, AppError> {
        if capability.is_empty()
            || capability.len() > 128
            || capability.chars().any(char::is_control)
        {
            return Err(AppError::validation("invalid elevation capability lookup"));
        }
        let row = sqlx::query(
            "SELECT *, UTC_TIMESTAMP(6) AS db_now FROM elevation_leases
             WHERE operator=? AND target_tenant=? AND capability=?
             AND revoked_at IS NULL AND expires_at > UTC_TIMESTAMP(6)
             ORDER BY granted_at DESC,id DESC LIMIT 1",
        )
        .bind(*operator.as_uuid())
        .bind(*tenant.as_uuid())
        .bind(capability)
        .fetch_optional(&self.pool)
        .await
        .map_err(my)?
        .ok_or_else(|| AppError::validation("no active elevation lease"))?;
        let lease = decode_lease(&row)?;
        let db_now: OffsetDateTime = row.try_get("db_now").map_err(my)?;
        lease.authorize_resource(resource_path, is_write, db_now)?;
        Ok(lease)
    }

    async fn revoke_durable(&self, command: RevokeElevationCommand) -> Result<bool, AppError> {
        validate_elevation_revocation_operation(
            &command.operation_key,
            &command.reason,
            command.actor,
        )?;
        let digest = payload_hash(&serde_json::json!({
            "lease_id": command.lease_id,
            "actor": command.actor,
            "operation_key": command.operation_key,
            "reason": command.reason,
        }))
        .map_err(my)?;
        let mut tx = self.pool.begin().await.map_err(my)?;
        let row = sqlx::query(
            "SELECT target_tenant,revoked_at FROM elevation_leases WHERE id=? FOR UPDATE",
        )
        .bind(*command.lease_id.as_uuid())
        .fetch_optional(&mut *tx)
        .await
        .map_err(my)?;
        let Some(row) = row else {
            tx.commit().await.map_err(my)?;
            return Ok(false);
        };
        let target_tenant: Uuid = row.try_get("target_tenant").map_err(my)?;
        if let Some(event) = sqlx::query(
            "SELECT request_hash FROM elevation_lease_events WHERE lease_id=? AND operation_key=?",
        )
        .bind(*command.lease_id.as_uuid())
        .bind(&command.operation_key)
        .fetch_optional(&mut *tx)
        .await
        .map_err(my)?
        {
            let stored: Vec<u8> = event.try_get("request_hash").map_err(my)?;
            if stored != digest {
                return Err(AppError::validation(
                    "elevation operation key reused with different revocation",
                ));
            }
            tx.commit().await.map_err(my)?;
            return Ok(false);
        }
        let already_revoked: Option<OffsetDateTime> = row.try_get("revoked_at").map_err(my)?;
        if already_revoked.is_some() {
            tx.commit().await.map_err(my)?;
            return Ok(false);
        }
        let now: OffsetDateTime = sqlx::query_scalar("SELECT UTC_TIMESTAMP(6)")
            .fetch_one(&mut *tx)
            .await
            .map_err(my)?;
        sqlx::query(
            "UPDATE elevation_leases SET revoked_at=?,revoked_by=?,revocation_reason=?
             WHERE id=? AND revoked_at IS NULL",
        )
        .bind(now)
        .bind(*command.actor.as_uuid())
        .bind(&command.reason)
        .bind(*command.lease_id.as_uuid())
        .execute(&mut *tx)
        .await
        .map_err(my)?;
        sqlx::query(
            "INSERT INTO elevation_lease_events
             (lease_id,event_id,target_tenant,actor_principal_id,action,reason,operation_key,request_hash)
             VALUES (?,?,?,?,'revoked',?,?,?)"
        )
        .bind(*command.lease_id.as_uuid()).bind(Uuid::now_v7()).bind(target_tenant)
        .bind(*command.actor.as_uuid()).bind(&command.reason).bind(&command.operation_key).bind(&digest)
        .execute(&mut *tx).await.map_err(my)?;
        tx.commit().await.map_err(my)?;
        Ok(true)
    }
}
