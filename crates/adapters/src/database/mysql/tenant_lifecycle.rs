//! MySQL durable tenant lifecycle repository.
//!
//! MySQL uses the platform control-plane database for this ledger. The row
//! lock serializes mutations per tenant; state, event and idempotency receipt
//! are committed in a single InnoDB transaction.

use platform_services::tenancy::{
    tenant_lifecycle_action, tenant_lifecycle_state_key, validate_lifecycle_operation,
    validate_lifecycle_state_reason, AllocateTenantResourceCommand, CreateTenantLifecycleCommand,
    DurableTenantLifecycleRepository, ReleaseTenantQuarantineCommand, ReleaseTenantResourceCommand,
    TenantLifecycleError, TenantLifecycleState, TenantProfile, TransitionTenantLifecycleCommand,
    VersionedTenantLifecycle,
};
use sqlx::{mysql::MySqlPool, types::Json, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::super::tenant_lifecycle::{
    apply_database_time, event_hash, event_hash_with_approver, payload_hash,
};

#[derive(Clone)]
pub struct MySqlTenantLifecycleRepository {
    pool: MySqlPool,
}

impl MySqlTenantLifecycleRepository {
    pub fn new(pool: MySqlPool) -> Self {
        Self { pool }
    }
}

fn store_error(error: impl std::fmt::Display) -> TenantLifecycleError {
    TenantLifecycleError::Storage(format!("mysql tenant lifecycle: {error}"))
}

fn validate_profile(profile: &TenantProfile) -> Result<(), TenantLifecycleError> {
    if !profile
        .region
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
        || profile.region.is_empty()
        || profile.region.len() > 32
    {
        return Err(TenantLifecycleError::InvalidResource(
            "invalid tenant region".into(),
        ));
    }
    if profile.quota.max_storage_bytes == 0
        || profile.quota.max_users == 0
        || profile.quota.max_requests_per_minute == 0
        || profile.quota.max_concurrent_jobs == 0
    {
        return Err(TenantLifecycleError::InvalidResource(
            "all tenant quotas must be positive".into(),
        ));
    }
    if !matches!(profile.state, TenantLifecycleState::Requested) {
        return Err(TenantLifecycleError::InvalidResource(
            "durable tenant creation must start in Requested state".into(),
        ));
    }
    if profile.usage != platform_services::tenancy::TenantUsage::default() {
        return Err(TenantLifecycleError::InvalidResource(
            "new tenants must start with zero resource usage".into(),
        ));
    }
    Ok(())
}

async fn load_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::MySql>,
    tenant_id: Uuid,
    lock: bool,
) -> Result<VersionedTenantLifecycle, TenantLifecycleError> {
    let sql = if lock {
        "SELECT tenant_id, organization_id, state_data, quota, usage, region, lifecycle_revision, updated_at
         FROM tenant_lifecycle_records WHERE tenant_id = ? FOR UPDATE"
    } else {
        "SELECT tenant_id, organization_id, state_data, quota, usage, region, lifecycle_revision, updated_at
         FROM tenant_lifecycle_records WHERE tenant_id = ?"
    };
    let row = sqlx::query(sql)
        .bind(tenant_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(store_error)?
        .ok_or_else(|| {
            TenantLifecycleError::NotFound(kernel::identity::TenantId::from_uuid(tenant_id))
        })?;
    let tenant: Uuid = row.try_get("tenant_id").map_err(store_error)?;
    let organization: Uuid = row.try_get("organization_id").map_err(store_error)?;
    let state: Json<TenantLifecycleState> = row.try_get("state_data").map_err(store_error)?;
    let quota: Json<platform_services::tenancy::TenantQuota> =
        row.try_get("quota").map_err(store_error)?;
    let usage: Json<platform_services::tenancy::TenantUsage> =
        row.try_get("usage").map_err(store_error)?;
    let region: String = row.try_get("region").map_err(store_error)?;
    let revision: i64 = row.try_get("lifecycle_revision").map_err(store_error)?;
    let updated_at: OffsetDateTime = row.try_get("updated_at").map_err(store_error)?;
    let created_at =
        sqlx::query_scalar::<_, OffsetDateTime>("SELECT created_at FROM tenants WHERE id = ?")
            .bind(tenant)
            .fetch_one(&mut **tx)
            .await
            .map_err(store_error)?;
    let profile = TenantProfile {
        id: kernel::identity::TenantId::from_uuid(tenant),
        organization_id: kernel::identity::OrganizationId::from_uuid(organization),
        state: state.0,
        quota: quota.0,
        usage: usage.0,
        region,
        created_at,
        updated_at,
    };
    let revision = u64::try_from(revision).map_err(store_error)?;
    Ok(VersionedTenantLifecycle { profile, revision })
}

async fn idempotent_result(
    tx: &mut sqlx::Transaction<'_, sqlx::MySql>,
    tenant_id: Uuid,
    operation_key: &str,
    request_hash: &[u8],
) -> Result<Option<VersionedTenantLifecycle>, TenantLifecycleError> {
    let row = sqlx::query(
        "SELECT request_hash, response FROM tenant_lifecycle_idempotency
         WHERE tenant_id = ? AND operation_key = ?",
    )
    .bind(tenant_id)
    .bind(operation_key)
    .fetch_optional(&mut **tx)
    .await
    .map_err(store_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let stored_hash: Vec<u8> = row.try_get("request_hash").map_err(store_error)?;
    if stored_hash.as_slice() != request_hash {
        return Err(TenantLifecycleError::IdempotencyConflict(
            kernel::identity::TenantId::from_uuid(tenant_id),
        ));
    }
    let response: Json<VersionedTenantLifecycle> = row.try_get("response").map_err(store_error)?;
    Ok(Some(response.0))
}

async fn latest_event_hash(
    tx: &mut sqlx::Transaction<'_, sqlx::MySql>,
    tenant_id: Uuid,
    revision: u64,
) -> Result<Option<Vec<u8>>, TenantLifecycleError> {
    if revision == 0 {
        return Ok(None);
    }
    let revision = i64::try_from(revision).map_err(store_error)?;
    sqlx::query_scalar(
        "SELECT event_hash FROM tenant_lifecycle_events WHERE tenant_id = ? AND revision = ?",
    )
    .bind(tenant_id)
    .bind(revision)
    .fetch_optional(&mut **tx)
    .await
    .map_err(store_error)
}

impl DurableTenantLifecycleRepository for MySqlTenantLifecycleRepository {
    async fn create_requested(
        &self,
        mut command: CreateTenantLifecycleCommand,
    ) -> Result<VersionedTenantLifecycle, TenantLifecycleError> {
        validate_profile(&command.profile)?;
        validate_lifecycle_operation(
            &command.operation_key,
            "created",
            &command.reason,
            command.actor,
        )?;
        let tenant_id = *command.profile.id.as_uuid();
        let request_material = serde_json::json!({
            "tenant_id": tenant_id,
            "organization_id": command.profile.organization_id,
            "quota": command.profile.quota,
            "region": command.profile.region,
            "actor": command.actor,
            "reason": command.reason,
        });
        let digest = payload_hash(&request_material).map_err(store_error)?;
        let mut tx = self.pool.begin().await.map_err(store_error)?;
        // Parent-row lock serializes concurrent first registration attempts.
        let tenant_created_at: Option<OffsetDateTime> =
            sqlx::query_scalar("SELECT created_at FROM tenants WHERE id = ? FOR UPDATE")
                .bind(tenant_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(store_error)?;
        let Some(tenant_created_at) = tenant_created_at else {
            return Err(TenantLifecycleError::NotFound(command.profile.id));
        };
        if let Some(replay) =
            idempotent_result(&mut tx, tenant_id, &command.operation_key, &digest).await?
        {
            tx.commit().await.map_err(store_error)?;
            return Ok(replay);
        }
        let already: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM tenant_lifecycle_records WHERE tenant_id = ?)",
        )
        .bind(tenant_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(store_error)?;
        if already {
            return Err(TenantLifecycleError::AlreadyExists(command.profile.id));
        }
        let now: OffsetDateTime = sqlx::query_scalar("SELECT UTC_TIMESTAMP(6)")
            .fetch_one(&mut *tx)
            .await
            .map_err(store_error)?;
        command.profile.created_at = tenant_created_at;
        command.profile.updated_at = now;
        let revision = 1_u64;
        let response = VersionedTenantLifecycle {
            profile: command.profile.clone(),
            revision,
        };
        let event_id = Uuid::now_v7();
        let hash = event_hash(
            tenant_id,
            revision,
            &command.operation_key,
            *command.actor.as_uuid(),
            "created",
            None,
            "requested",
            &command.reason,
            None,
        )
        .map_err(store_error)?;
        sqlx::query(
            "INSERT INTO tenant_lifecycle_records
             (tenant_id, organization_id, state, state_data, region, quota, usage, lifecycle_revision, updated_at)
             VALUES (?,?,'requested',?,?,?,?,1,?)"
        )
        .bind(tenant_id).bind(*command.profile.organization_id.as_uuid())
        .bind(Json(command.profile.state.clone())).bind(&command.profile.region)
        .bind(Json(command.profile.quota.clone())).bind(Json(command.profile.usage.clone()))
        .bind(now).execute(&mut *tx).await.map_err(store_error)?;
        sqlx::query(
            "INSERT INTO tenant_lifecycle_events
             (tenant_id, revision, event_id, operation_key, actor_principal_id, action, from_state, to_state, reason, previous_hash, event_hash)
             VALUES (?,1,?,?,?,'created',NULL,'requested',?,NULL,?)"
        )
        .bind(tenant_id).bind(event_id).bind(&command.operation_key).bind(*command.actor.as_uuid())
        .bind(&command.reason).bind(&hash).execute(&mut *tx).await.map_err(store_error)?;
        sqlx::query(
            "INSERT INTO tenant_lifecycle_idempotency (tenant_id, operation_key, request_hash, response)
             VALUES (?,?,?,?)"
        )
        .bind(tenant_id).bind(&command.operation_key).bind(&digest)
        .bind(Json(response.clone())).execute(&mut *tx).await.map_err(store_error)?;
        tx.commit().await.map_err(store_error)?;
        Ok(response)
    }

    async fn get_versioned(
        &self,
        tenant_id: &kernel::identity::TenantId,
    ) -> Result<VersionedTenantLifecycle, TenantLifecycleError> {
        let mut tx = self.pool.begin().await.map_err(store_error)?;
        let result = load_in_tx(&mut tx, *tenant_id.as_uuid(), false).await?;
        tx.commit().await.map_err(store_error)?;
        Ok(result)
    }

    async fn transition_durable(
        &self,
        command: TransitionTenantLifecycleCommand,
    ) -> Result<VersionedTenantLifecycle, TenantLifecycleError> {
        let action = tenant_lifecycle_action(&command.target_state);
        validate_lifecycle_state_reason(&command.target_state, &command.reason)?;
        validate_lifecycle_operation(
            &command.operation_key,
            action,
            &command.reason,
            command.actor,
        )?;
        let tenant_id = *command.tenant_id.as_uuid();
        let mut request_for_hash = command.clone();
        request_for_hash.target_state =
            apply_database_time(request_for_hash.target_state, OffsetDateTime::UNIX_EPOCH);
        let digest = payload_hash(&request_for_hash).map_err(store_error)?;
        let mut tx = self.pool.begin().await.map_err(store_error)?;
        let current = load_in_tx(&mut tx, tenant_id, true).await?;
        if let Some(replay) =
            idempotent_result(&mut tx, tenant_id, &command.operation_key, &digest).await?
        {
            tx.commit().await.map_err(store_error)?;
            return Ok(replay);
        }
        if current.revision != command.expected_revision {
            return Err(TenantLifecycleError::RevisionConflict {
                tenant_id: command.tenant_id,
                expected: command.expected_revision,
                actual: current.revision,
            });
        }
        let now: OffsetDateTime = sqlx::query_scalar("SELECT UTC_TIMESTAMP(6)")
            .fetch_one(&mut *tx)
            .await
            .map_err(store_error)?;
        let from_key = tenant_lifecycle_state_key(&current.profile.state);
        let mut profile = current.profile;
        profile.transition_to(apply_database_time(command.target_state, now), now)?;
        let revision = current
            .revision
            .checked_add(1)
            .ok_or_else(|| TenantLifecycleError::Storage("lifecycle revision overflow".into()))?;
        let previous = latest_event_hash(&mut tx, tenant_id, current.revision)
            .await?
            .ok_or_else(|| {
                TenantLifecycleError::Storage(
                    "lifecycle event chain is missing the current revision".into(),
                )
            })?;
        let to_key = tenant_lifecycle_state_key(&profile.state);
        let event_id = Uuid::now_v7();
        let hash = event_hash(
            tenant_id,
            revision,
            &command.operation_key,
            *command.actor.as_uuid(),
            action,
            Some(from_key),
            to_key,
            &command.reason,
            Some(&previous),
        )
        .map_err(store_error)?;
        let revision_sql = i64::try_from(revision).map_err(store_error)?;
        sqlx::query(
            "UPDATE tenant_lifecycle_records SET state=?, state_data=?, region=?, quota=?, usage=?,
             lifecycle_revision=?, updated_at=? WHERE tenant_id=?",
        )
        .bind(to_key)
        .bind(Json(profile.state.clone()))
        .bind(&profile.region)
        .bind(Json(profile.quota.clone()))
        .bind(Json(profile.usage.clone()))
        .bind(revision_sql)
        .bind(now)
        .bind(tenant_id)
        .execute(&mut *tx)
        .await
        .map_err(store_error)?;
        sqlx::query(
            "INSERT INTO tenant_lifecycle_events
             (tenant_id, revision, event_id, operation_key, actor_principal_id, action, from_state, to_state, reason, previous_hash, event_hash)
             VALUES (?,?,?,?,?,?,?,?,?,?,?)"
        )
        .bind(tenant_id).bind(revision_sql).bind(event_id).bind(&command.operation_key)
        .bind(*command.actor.as_uuid()).bind(action).bind(from_key).bind(to_key)
        .bind(&command.reason).bind(&previous).bind(&hash).execute(&mut *tx).await.map_err(store_error)?;
        profile.updated_at = now;
        let response = VersionedTenantLifecycle { profile, revision };
        sqlx::query(
            "INSERT INTO tenant_lifecycle_idempotency (tenant_id, operation_key, request_hash, response)
             VALUES (?,?,?,?)"
        )
        .bind(tenant_id).bind(&command.operation_key).bind(&digest)
        .bind(Json(response.clone())).execute(&mut *tx).await.map_err(store_error)?;
        tx.commit().await.map_err(store_error)?;
        Ok(response)
    }

    async fn allocate_resource_durable(
        &self,
        command: AllocateTenantResourceCommand,
    ) -> Result<VersionedTenantLifecycle, TenantLifecycleError> {
        validate_lifecycle_operation(
            &command.operation_key,
            "resource_allocate",
            &command.reason,
            command.actor,
        )?;
        let tenant_id = *command.tenant_id.as_uuid();
        let digest = payload_hash(&command).map_err(store_error)?;
        let mut tx = self.pool.begin().await.map_err(store_error)?;
        let current = load_in_tx(&mut tx, tenant_id, true).await?;
        if let Some(replay) =
            idempotent_result(&mut tx, tenant_id, &command.operation_key, &digest).await?
        {
            tx.commit().await.map_err(store_error)?;
            return Ok(replay);
        }
        if current.revision != command.expected_revision {
            return Err(TenantLifecycleError::RevisionConflict {
                tenant_id: command.tenant_id,
                expected: command.expected_revision,
                actual: current.revision,
            });
        }
        let now: OffsetDateTime = sqlx::query_scalar("SELECT UTC_TIMESTAMP(6)")
            .fetch_one(&mut *tx)
            .await
            .map_err(store_error)?;
        let mut profile = current.profile;
        profile.allocate_resource(&command.resource, command.amount, now)?;
        let revision = current
            .revision
            .checked_add(1)
            .ok_or_else(|| TenantLifecycleError::Storage("lifecycle revision overflow".into()))?;
        let previous = latest_event_hash(&mut tx, tenant_id, current.revision)
            .await?
            .ok_or_else(|| {
                TenantLifecycleError::Storage(
                    "lifecycle event chain is missing the current revision".into(),
                )
            })?;
        let state_key = tenant_lifecycle_state_key(&profile.state);
        let event_id = Uuid::now_v7();
        let hash = event_hash(
            tenant_id,
            revision,
            &command.operation_key,
            *command.actor.as_uuid(),
            "resource_allocate",
            Some(state_key),
            state_key,
            &command.reason,
            Some(&previous),
        )
        .map_err(store_error)?;
        let revision_sql = i64::try_from(revision).map_err(store_error)?;
        sqlx::query(
            "UPDATE tenant_lifecycle_records SET usage=?, lifecycle_revision=?, updated_at=? WHERE tenant_id=?"
        )
        .bind(Json(profile.usage.clone())).bind(revision_sql).bind(now).bind(tenant_id)
        .execute(&mut *tx).await.map_err(store_error)?;
        sqlx::query(
            "INSERT INTO tenant_lifecycle_events
             (tenant_id, revision, event_id, operation_key, actor_principal_id, action, from_state, to_state, reason, previous_hash, event_hash)
             VALUES (?,?,?,?,?,'resource_allocate',?,?,?, ?,?)"
        )
        .bind(tenant_id).bind(revision_sql).bind(event_id).bind(&command.operation_key)
        .bind(*command.actor.as_uuid()).bind(state_key).bind(state_key).bind(&command.reason).bind(&previous).bind(&hash)
        .execute(&mut *tx).await.map_err(store_error)?;
        let response = VersionedTenantLifecycle { profile, revision };
        sqlx::query(
            "INSERT INTO tenant_lifecycle_idempotency (tenant_id, operation_key, request_hash, response)
             VALUES (?,?,?,?)"
        )
        .bind(tenant_id).bind(&command.operation_key).bind(&digest).bind(Json(response.clone()))
        .execute(&mut *tx).await.map_err(store_error)?;
        tx.commit().await.map_err(store_error)?;
        Ok(response)
    }

    async fn release_resource_durable(
        &self,
        command: ReleaseTenantResourceCommand,
    ) -> Result<VersionedTenantLifecycle, TenantLifecycleError> {
        validate_lifecycle_operation(
            &command.operation_key,
            "resource_release",
            &command.reason,
            command.actor,
        )?;
        let tenant_id = *command.tenant_id.as_uuid();
        let digest = payload_hash(&command).map_err(store_error)?;
        let mut tx = self.pool.begin().await.map_err(store_error)?;
        let current = load_in_tx(&mut tx, tenant_id, true).await?;
        if let Some(replay) =
            idempotent_result(&mut tx, tenant_id, &command.operation_key, &digest).await?
        {
            tx.commit().await.map_err(store_error)?;
            return Ok(replay);
        }
        if current.revision != command.expected_revision {
            return Err(TenantLifecycleError::RevisionConflict {
                tenant_id: command.tenant_id,
                expected: command.expected_revision,
                actual: current.revision,
            });
        }
        let now: OffsetDateTime = sqlx::query_scalar("SELECT UTC_TIMESTAMP(6)")
            .fetch_one(&mut *tx)
            .await
            .map_err(store_error)?;
        let mut profile = current.profile;
        profile.release_resource(&command.resource, command.amount, now)?;
        let revision = current
            .revision
            .checked_add(1)
            .ok_or_else(|| TenantLifecycleError::Storage("lifecycle revision overflow".into()))?;
        let previous = latest_event_hash(&mut tx, tenant_id, current.revision)
            .await?
            .ok_or_else(|| {
                TenantLifecycleError::Storage(
                    "lifecycle event chain is missing the current revision".into(),
                )
            })?;
        let state_key = tenant_lifecycle_state_key(&profile.state);
        let event_id = Uuid::now_v7();
        let hash = event_hash(
            tenant_id,
            revision,
            &command.operation_key,
            *command.actor.as_uuid(),
            "resource_release",
            Some(state_key),
            state_key,
            &command.reason,
            Some(&previous),
        )
        .map_err(store_error)?;
        let revision_sql = i64::try_from(revision).map_err(store_error)?;
        sqlx::query(
            "UPDATE tenant_lifecycle_records SET usage=?, lifecycle_revision=?, updated_at=? WHERE tenant_id=?"
        )
        .bind(Json(profile.usage.clone())).bind(revision_sql).bind(now).bind(tenant_id)
        .execute(&mut *tx).await.map_err(store_error)?;
        sqlx::query(
            "INSERT INTO tenant_lifecycle_events
             (tenant_id, revision, event_id, operation_key, actor_principal_id, action, from_state, to_state, reason, previous_hash, event_hash)
             VALUES (?,?,?,?,?,'resource_release',?,?,?, ?,?)"
        )
        .bind(tenant_id).bind(revision_sql).bind(event_id).bind(&command.operation_key)
        .bind(*command.actor.as_uuid()).bind(state_key).bind(state_key).bind(&command.reason).bind(&previous).bind(&hash)
        .execute(&mut *tx).await.map_err(store_error)?;
        let response = VersionedTenantLifecycle { profile, revision };
        sqlx::query(
            "INSERT INTO tenant_lifecycle_idempotency (tenant_id, operation_key, request_hash, response)
             VALUES (?,?,?,?)"
        )
        .bind(tenant_id).bind(&command.operation_key).bind(&digest).bind(Json(response.clone()))
        .execute(&mut *tx).await.map_err(store_error)?;
        tx.commit().await.map_err(store_error)?;
        Ok(response)
    }

    async fn release_quarantine_durable(
        &self,
        command: ReleaseTenantQuarantineCommand,
    ) -> Result<VersionedTenantLifecycle, TenantLifecycleError> {
        validate_lifecycle_operation(
            &command.operation_key,
            "quarantine_release",
            &command.reason,
            command.actor,
        )?;
        if command.actor == command.approver
            || command.approver.is_anonymous()
            || command.approver == kernel::identity::PrincipalId::system()
        {
            return Err(TenantLifecycleError::InvalidResource(
                "quarantine release requires a distinct authenticated non-system approver".into(),
            ));
        }
        let tenant_id = *command.tenant_id.as_uuid();
        let digest = payload_hash(&command).map_err(store_error)?;
        let mut tx = self.pool.begin().await.map_err(store_error)?;
        let current = load_in_tx(&mut tx, tenant_id, true).await?;
        if let Some(replay) =
            idempotent_result(&mut tx, tenant_id, &command.operation_key, &digest).await?
        {
            tx.commit().await.map_err(store_error)?;
            return Ok(replay);
        }
        if current.revision != command.expected_revision {
            return Err(TenantLifecycleError::RevisionConflict {
                tenant_id: command.tenant_id,
                expected: command.expected_revision,
                actual: current.revision,
            });
        }
        let now: OffsetDateTime = sqlx::query_scalar("SELECT UTC_TIMESTAMP(6)")
            .fetch_one(&mut *tx)
            .await
            .map_err(store_error)?;
        let from_key = tenant_lifecycle_state_key(&current.profile.state);
        if from_key != "quarantined" {
            return Err(TenantLifecycleError::InvalidTransition {
                from: current.profile.state.label().to_string(),
                to: "Suspended".into(),
            });
        }
        let mut profile = current.profile;
        profile.release_quarantine(&command.reason, now)?;
        let revision = current
            .revision
            .checked_add(1)
            .ok_or_else(|| TenantLifecycleError::Storage("lifecycle revision overflow".into()))?;
        let previous = latest_event_hash(&mut tx, tenant_id, current.revision)
            .await?
            .ok_or_else(|| {
                TenantLifecycleError::Storage(
                    "lifecycle event chain is missing the current revision".into(),
                )
            })?;
        let event_id = Uuid::now_v7();
        let hash = event_hash_with_approver(
            tenant_id,
            revision,
            &command.operation_key,
            *command.actor.as_uuid(),
            *command.approver.as_uuid(),
            "quarantine_release",
            Some(from_key),
            "suspended",
            &command.reason,
            Some(&previous),
        )
        .map_err(store_error)?;
        let revision_sql = i64::try_from(revision).map_err(store_error)?;
        sqlx::query(
            "UPDATE tenant_lifecycle_records SET state='suspended', state_data=?,
             lifecycle_revision=?, updated_at=? WHERE tenant_id=?",
        )
        .bind(Json(profile.state.clone()))
        .bind(revision_sql)
        .bind(now)
        .bind(tenant_id)
        .execute(&mut *tx)
        .await
        .map_err(store_error)?;
        sqlx::query(
            "INSERT INTO tenant_lifecycle_events
             (tenant_id, revision, event_id, operation_key, actor_principal_id, approver_principal_id, action, from_state, to_state, reason, previous_hash, event_hash)
             VALUES (?,?,?,?,?,?,'quarantine_release',?,'suspended',?,?,?)"
        )
            .bind(tenant_id).bind(revision_sql).bind(event_id).bind(&command.operation_key)
            .bind(*command.actor.as_uuid()).bind(*command.approver.as_uuid())
            .bind(from_key).bind(&command.reason).bind(&previous).bind(&hash)
            .execute(&mut *tx).await.map_err(store_error)?;
        profile.updated_at = now;
        let response = VersionedTenantLifecycle { profile, revision };
        sqlx::query(
            "INSERT INTO tenant_lifecycle_idempotency (tenant_id, operation_key, request_hash, response)
             VALUES (?,?,?,?)"
        )
            .bind(tenant_id).bind(&command.operation_key).bind(&digest).bind(Json(response.clone()))
            .execute(&mut *tx).await.map_err(store_error)?;
        tx.commit().await.map_err(store_error)?;
        Ok(response)
    }
}
