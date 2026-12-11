//! Durable PostgreSQL support-elevation repository.
//! Grant and revocation state changes are atomic with their append-only event
//! and operation receipt. The control-plane DB role is required.

use eghil_elevation::{
    validate_elevation_operation, validate_elevation_revocation_operation,
    DurableElevationRepository, ElevationLease, GrantElevationCommand, RevokeElevationCommand,
};
use eghil_foundation::{AppError, LeaseId, PrincipalId, TenantId};
use sqlx::{postgres::PgPool, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::super::tenant_lifecycle::payload_hash;

#[derive(Clone)]
pub struct PgElevationRepository {
    pool: PgPool,
}

impl PgElevationRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn pg(error: impl std::fmt::Display) -> AppError {
    AppError::persistence(format!("postgres elevation repository: {error}"))
}

fn decode_lease(row: &sqlx::postgres::PgRow) -> Result<ElevationLease, AppError> {
    Ok(ElevationLease {
        id: LeaseId::from_uuid(row.try_get("id").map_err(pg)?),
        operator: PrincipalId::from_uuid(row.try_get("operator").map_err(pg)?),
        target_tenant: TenantId::from_uuid(row.try_get("target_tenant").map_err(pg)?),
        capability: row.try_get("capability").map_err(pg)?,
        scope_paths: row.try_get("scope_paths").map_err(pg)?,
        reason: row.try_get("reason").map_err(pg)?,
        approver: PrincipalId::from_uuid(row.try_get("approver").map_err(pg)?),
        read_only: row.try_get("read_only").map_err(pg)?,
        granted_at: row.try_get("granted_at").map_err(pg)?,
        expires_at: row.try_get("expires_at").map_err(pg)?,
        revoked_at: row.try_get("revoked_at").map_err(pg)?,
    })
}

impl DurableElevationRepository for PgElevationRepository {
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
        let mut tx = self.pool.begin().await.map_err(pg)?;
        let tenant_exists: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM tenants WHERE id=$1 FOR UPDATE")
                .bind(*command.lease.target_tenant.as_uuid())
                .fetch_optional(&mut *tx)
                .await
                .map_err(pg)?;
        if tenant_exists.is_none() {
            return Err(AppError::validation("target tenant does not exist"));
        }
        let now: OffsetDateTime = sqlx::query_scalar("SELECT clock_timestamp()")
            .fetch_one(&mut *tx)
            .await
            .map_err(pg)?;
        command.lease.granted_at = now;
        command.lease.validate(now)?;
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
        .map_err(pg)?;
        let existing_event = sqlx::query(
            "SELECT request_hash FROM elevation_lease_events WHERE lease_id=$1 AND operation_key=$2"
        ).bind(*command.lease.id.as_uuid()).bind(&command.operation_key)
            .fetch_optional(&mut *tx).await.map_err(pg)?;
        if let Some(event) = existing_event {
            let stored: Vec<u8> = event.try_get("request_hash").map_err(pg)?;
            if stored != digest {
                return Err(AppError::validation(
                    "elevation operation key reused with different grant",
                ));
            }
            let row = sqlx::query("SELECT * FROM elevation_leases WHERE id=$1")
                .bind(*command.lease.id.as_uuid())
                .fetch_one(&mut *tx)
                .await
                .map_err(pg)?;
            let lease = decode_lease(&row)?;
            tx.commit().await.map_err(pg)?;
            return Ok(lease);
        }
        let already: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM elevation_leases WHERE id=$1)")
                .bind(*command.lease.id.as_uuid())
                .fetch_one(&mut *tx)
                .await
                .map_err(pg)?;
        if already {
            return Err(AppError::validation("elevation lease id already exists"));
        }
        sqlx::query(
            "INSERT INTO elevation_leases
             (id,operator,target_tenant,capability,scope_paths,reason,approver,read_only,granted_at,expires_at)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)"
        )
        .bind(*command.lease.id.as_uuid()).bind(*command.lease.operator.as_uuid())
        .bind(*command.lease.target_tenant.as_uuid()).bind(&command.lease.capability)
        .bind(&command.lease.scope_paths).bind(&command.lease.reason)
        .bind(*command.lease.approver.as_uuid()).bind(command.lease.read_only)
        .bind(command.lease.granted_at).bind(command.lease.expires_at)
        .execute(&mut *tx).await.map_err(pg)?;
        sqlx::query(
            "INSERT INTO elevation_lease_events
             (lease_id,event_id,target_tenant,actor_principal_id,action,reason,operation_key,request_hash)
             VALUES ($1,$2,$3,$4,'granted',$5,$6,$7)"
        )
        .bind(*command.lease.id.as_uuid()).bind(Uuid::now_v7())
        .bind(*command.lease.target_tenant.as_uuid()).bind(*command.actor.as_uuid())
        .bind(&command.lease.reason).bind(&command.operation_key).bind(&digest)
        .execute(&mut *tx).await.map_err(pg)?;
        tx.commit().await.map_err(pg)?;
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
            "SELECT *, clock_timestamp() AS db_now FROM elevation_leases WHERE operator=$1 AND target_tenant=$2 AND capability=$3
             AND revoked_at IS NULL AND expires_at > clock_timestamp()
             ORDER BY granted_at DESC,id DESC LIMIT 1"
        )
        .bind(*operator.as_uuid()).bind(*tenant.as_uuid()).bind(capability)
        .fetch_optional(&self.pool).await.map_err(pg)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let lease = decode_lease(&row)?;
        let db_now: OffsetDateTime = row.try_get("db_now").map_err(pg)?;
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
            "SELECT *, clock_timestamp() AS db_now FROM elevation_leases
             WHERE operator=$1 AND target_tenant=$2 AND capability=$3
             AND revoked_at IS NULL AND expires_at > clock_timestamp()
             ORDER BY granted_at DESC,id DESC LIMIT 1",
        )
        .bind(*operator.as_uuid())
        .bind(*tenant.as_uuid())
        .bind(capability)
        .fetch_optional(&self.pool)
        .await
        .map_err(pg)?
        .ok_or_else(|| AppError::validation("no active elevation lease"))?;
        let lease = decode_lease(&row)?;
        let db_now: OffsetDateTime = row.try_get("db_now").map_err(pg)?;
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
        .map_err(pg)?;
        let mut tx = self.pool.begin().await.map_err(pg)?;
        let row = sqlx::query(
            "SELECT target_tenant,revoked_at FROM elevation_leases WHERE id=$1 FOR UPDATE",
        )
        .bind(*command.lease_id.as_uuid())
        .fetch_optional(&mut *tx)
        .await
        .map_err(pg)?;
        let Some(row) = row else {
            tx.commit().await.map_err(pg)?;
            return Ok(false);
        };
        let target_tenant: Uuid = row.try_get("target_tenant").map_err(pg)?;
        if let Some(event) = sqlx::query(
            "SELECT request_hash FROM elevation_lease_events WHERE lease_id=$1 AND operation_key=$2"
        ).bind(*command.lease_id.as_uuid()).bind(&command.operation_key)
            .fetch_optional(&mut *tx).await.map_err(pg)? {
            let stored: Vec<u8> = event.try_get("request_hash").map_err(pg)?;
            if stored != digest { return Err(AppError::validation("elevation operation key reused with different revocation")); }
            tx.commit().await.map_err(pg)?;
            return Ok(false);
        }
        let already_revoked: Option<OffsetDateTime> = row.try_get("revoked_at").map_err(pg)?;
        if already_revoked.is_some() {
            tx.commit().await.map_err(pg)?;
            return Ok(false);
        }
        let now: OffsetDateTime = sqlx::query_scalar("SELECT clock_timestamp()")
            .fetch_one(&mut *tx)
            .await
            .map_err(pg)?;
        sqlx::query(
            "UPDATE elevation_leases SET revoked_at=$2,revoked_by=$3,revocation_reason=$4
             WHERE id=$1 AND revoked_at IS NULL",
        )
        .bind(*command.lease_id.as_uuid())
        .bind(now)
        .bind(*command.actor.as_uuid())
        .bind(&command.reason)
        .execute(&mut *tx)
        .await
        .map_err(pg)?;
        sqlx::query(
            "INSERT INTO elevation_lease_events
             (lease_id,event_id,target_tenant,actor_principal_id,action,reason,operation_key,request_hash)
             VALUES ($1,$2,$3,$4,'revoked',$5,$6,$7)"
        )
        .bind(*command.lease_id.as_uuid()).bind(Uuid::now_v7()).bind(target_tenant)
        .bind(*command.actor.as_uuid()).bind(&command.reason).bind(&command.operation_key).bind(&digest)
        .execute(&mut *tx).await.map_err(pg)?;
        tx.commit().await.map_err(pg)?;
        Ok(true)
    }
}
