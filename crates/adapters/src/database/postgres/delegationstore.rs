//! Durable delegation grants on PostgreSQL. Payload digests detect schema or
//! row tampering; revocation is a retained tombstone and parent FK is tenant-scoped.

use eghil_foundation::AppError;
use kernel::agent::DelegationGrant;
use kernel::identity::TenantId;
use platform_services::identity::delegation::{
    validate_child_grant, validate_grant_shape, validate_root_grant, DelegationGrantRecord,
    DelegationGrantStore,
};
use sha2::{Digest, Sha256};
use sqlx::postgres::PgPool;
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use super::bridge::block_on;

pub struct PgDelegationGrantStore {
    pool: PgPool,
}

impl PgDelegationGrantStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn pg(error: impl std::fmt::Display) -> AppError {
    AppError::persistence(format!("delegation_grants: {error}"))
}

fn normalize_db_timestamp(value: OffsetDateTime) -> Result<OffsetDateTime, AppError> {
    let micros = (value.nanosecond() / 1_000) * 1_000;
    value
        .replace_nanosecond(micros)
        .map_err(|error| AppError::validation(format!("delegation timestamp precision: {error}")))
}

fn validate_grant(
    grant: &DelegationGrant,
    now: OffsetDateTime,
) -> Result<OffsetDateTime, AppError> {
    validate_grant_shape(grant)?;
    grant
        .validate_at(now)
        .map_err(|error| AppError::denied(error.to_string()))?;
    let expires_at = OffsetDateTime::parse(
        &grant.expires_at_utc,
        &time::format_description::well_known::Rfc3339,
    )
    .map_err(|_| AppError::validation("delegation grant expiry must be RFC3339"))?;
    normalize_db_timestamp(expires_at)
}

fn payload_and_digest(grant: &DelegationGrant) -> Result<(serde_json::Value, Vec<u8>), AppError> {
    let value = serde_json::to_value(grant).map_err(pg)?;
    let bytes = serde_json::to_vec(&value).map_err(pg)?;
    let digest = Sha256::digest(&bytes).to_vec();
    Ok((value, digest))
}

fn hydrate(
    tenant_id: TenantId,
    grant_id: &str,
    payload: serde_json::Value,
    digest: Vec<u8>,
    issuer_principal: Uuid,
    target_agent: Uuid,
    expires_at: OffsetDateTime,
    created_at: OffsetDateTime,
    revoked_at: Option<OffsetDateTime>,
) -> Result<DelegationGrantRecord, AppError> {
    let bytes = serde_json::to_vec(&payload).map_err(pg)?;
    let expected = Sha256::digest(&bytes);
    if digest.len() != expected.len() || expected.as_slice() != digest.as_slice() {
        return Err(AppError::persistence(
            "delegation grant payload digest mismatch",
        ));
    }
    let grant: DelegationGrant = serde_json::from_value(payload).map_err(pg)?;
    if grant.tenant_id != tenant_id
        || grant.grant_id != grant_id
        || grant.is_revoked
        || grant.issuer_principal.0 != issuer_principal
        || grant.target_agent.0 != target_agent
        || normalize_db_timestamp(
            OffsetDateTime::parse(
                &grant.expires_at_utc,
                &time::format_description::well_known::Rfc3339,
            )
            .map_err(|_| AppError::persistence("delegation payload expiry is invalid"))?,
        )? != expires_at
    {
        return Err(AppError::persistence(
            "delegation grant row/payload identity mismatch",
        ));
    }
    Ok(DelegationGrantRecord {
        grant,
        created_at,
        revoked_at,
    })
}

impl DelegationGrantStore for PgDelegationGrantStore {
    fn insert(&self, grant: DelegationGrant, created_at: OffsetDateTime) -> Result<(), AppError> {
        let expires_at = validate_grant(&grant, created_at)?;
        let (payload, digest) = payload_and_digest(&grant)?;
        let pool = self.pool.clone();
        block_on(async move {
            let mut tx = pool.begin().await.map_err(pg)?;
            sqlx::query("SELECT set_config('kelson.tenant_id', $1, true)")
                .bind(grant.tenant_id.to_string())
                .execute(&mut *tx)
                .await
                .map_err(pg)?;
            // Lock every ancestor in tenant scope while validating the child. A concurrent
            // revocation must serialize before or after this insert, never race through it.
            let mut child = grant.clone();
            let mut visited = std::collections::HashSet::new();
            for _ in 0..=platform_services::identity::delegation::MAX_DELEGATION_DEPTH {
                let Some(parent_id) = child.parent_grant_id.as_deref() else {
                    validate_root_grant(&child, created_at)?;
                    break;
                };
                if !visited.insert(parent_id.to_string()) || parent_id == child.grant_id.as_str() {
                    return Err(AppError::validation("delegation parent cycle detected"));
                }
                let row = sqlx::query(
                    "SELECT grant_payload, grant_digest, issuer_principal, target_agent, expires_at, created_at, revoked_at
                     FROM delegation_grants WHERE tenant_id = $1 AND grant_id = $2 FOR UPDATE",
                )
                .bind(grant.tenant_id.0)
                .bind(parent_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(pg)?
                .ok_or_else(|| AppError::denied("delegation parent grant is missing"))?;
                let parent = hydrate(
                    grant.tenant_id,
                    parent_id,
                    row.try_get("grant_payload").map_err(pg)?,
                    row.try_get("grant_digest").map_err(pg)?,
                    row.try_get("issuer_principal").map_err(pg)?,
                    row.try_get("target_agent").map_err(pg)?,
                    row.try_get("expires_at").map_err(pg)?,
                    row.try_get("created_at").map_err(pg)?,
                    row.try_get("revoked_at").map_err(pg)?,
                )?;
                if parent.revoked_at.is_some() {
                    return Err(AppError::denied("delegation parent grant is revoked"));
                }
                validate_child_grant(&parent.grant, &child, created_at)?;
                child = parent.grant;
            }
            let result = sqlx::query(
                "INSERT INTO delegation_grants
                    (tenant_id, grant_id, parent_grant_id, issuer_principal, target_agent,
                     grant_payload, grant_digest, created_at, expires_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            )
            .bind(grant.tenant_id.0)
            .bind(&grant.grant_id)
            .bind(&grant.parent_grant_id)
            .bind(grant.issuer_principal.0)
            .bind(grant.target_agent.0)
            .bind(payload)
            .bind(digest)
            .bind(created_at)
            .bind(expires_at)
            .execute(&mut *tx)
            .await;
            match result {
                Ok(_) => {
                    tx.commit().await.map_err(pg)?;
                    Ok(())
                }
                Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("23505") => Err(
                    AppError::conflict("delegation grant id already exists in tenant"),
                ),
                Err(error) => Err(pg(error)),
            }
        })
    }

    fn get(
        &self,
        tenant_id: TenantId,
        grant_id: &str,
    ) -> Result<Option<DelegationGrantRecord>, AppError> {
        if grant_id.is_empty() || grant_id.len() > 128 {
            return Err(AppError::validation("invalid delegation grant id"));
        }
        let pool = self.pool.clone();
        let grant_id = grant_id.to_string();
        block_on(async move {
            let mut tx = pool.begin().await.map_err(pg)?;
            sqlx::query("SELECT set_config('kelson.tenant_id', $1, true)")
                .bind(tenant_id.to_string())
                .execute(&mut *tx)
                .await
                .map_err(pg)?;
            let row = sqlx::query(
                "SELECT grant_payload, grant_digest, issuer_principal, target_agent, expires_at, created_at, revoked_at
                 FROM delegation_grants WHERE tenant_id = $1 AND grant_id = $2",
            )
            .bind(tenant_id.0)
            .bind(&grant_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg)?;
            let record = row
                .map(|row| {
                    hydrate(
                        tenant_id,
                        &grant_id,
                        row.try_get("grant_payload").map_err(pg)?,
                        row.try_get("grant_digest").map_err(pg)?,
                        row.try_get("issuer_principal").map_err(pg)?,
                        row.try_get("target_agent").map_err(pg)?,
                        row.try_get("expires_at").map_err(pg)?,
                        row.try_get("created_at").map_err(pg)?,
                        row.try_get("revoked_at").map_err(pg)?,
                    )
                })
                .transpose()?;
            tx.commit().await.map_err(pg)?;
            Ok(record)
        })
    }

    fn revoke(
        &self,
        tenant_id: TenantId,
        grant_id: &str,
        revoked_at: OffsetDateTime,
    ) -> Result<bool, AppError> {
        let pool = self.pool.clone();
        let grant_id = grant_id.to_string();
        block_on(async move {
            let mut tx = pool.begin().await.map_err(pg)?;
            sqlx::query("SELECT set_config('kelson.tenant_id', $1, true)")
                .bind(tenant_id.to_string())
                .execute(&mut *tx)
                .await
                .map_err(pg)?;
            let result = sqlx::query(
                "UPDATE delegation_grants SET revoked_at = $3
                 WHERE tenant_id = $1 AND grant_id = $2 AND revoked_at IS NULL",
            )
            .bind(tenant_id.0)
            .bind(&grant_id)
            .bind(revoked_at)
            .execute(&mut *tx)
            .await
            .map_err(pg)?;
            tx.commit().await.map_err(pg)?;
            Ok(result.rows_affected() == 1)
        })
    }
}
