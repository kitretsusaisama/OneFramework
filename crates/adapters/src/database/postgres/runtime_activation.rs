//! PostgreSQL-backed, cross-process runtime activation authority.
//!
//! Every mutation validates the live fencing lease and updates the activation
//! head plus append-only event stream in one transaction. Local serving pointers
//! are projections of this authority; they are not independently authoritative.

use crate::coordination::fencing::{CoordinationScope, FencingToken};
use crate::database::postgres::fencing::PgFencingAuthority;
use eghil_contracts::{
    validate_authority_key, RuntimeActivationAuthority, RuntimeActivationIntent,
    RuntimeActivationState, RuntimeActivationStatus, RuntimeGenerationRef,
};
use eghil_foundation::{futures::BoxFuture, AppError};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

const LOCK_PREFIX: &str = "runtime-activation:";
const RESOURCE_KEY: &str = "active-generation-head";

#[derive(Clone)]
pub struct PgRuntimeActivationAuthority {
    pool: PgPool,
}

impl PgRuntimeActivationAuthority {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    fn db_error(context: &str, error: impl std::fmt::Display) -> AppError {
        AppError::persistence(format!("{context}: {error}"))
    }

    fn fence_error(error: impl std::fmt::Display) -> AppError {
        AppError::conflict(format!("runtime activation fencing rejected: {error}"))
    }

    /// Returns the exact lock id callers must use with the corresponding durable fencing authority.
    pub fn fencing_lock_id(authority_key: &str) -> Result<String, AppError> {
        validate_authority_key(authority_key)?;
        Ok(format!("{LOCK_PREFIX}{authority_key}"))
    }

    async fn validate_fence(
        tx: &mut Transaction<'_, Postgres>,
        authority_key: &str,
        fencing_epoch: u64,
    ) -> Result<(), AppError> {
        let token = FencingToken::new(fencing_epoch).map_err(AppError::validation)?;
        let lock_id = Self::fencing_lock_id(authority_key)?;
        PgFencingAuthority::check_and_advance_resource_fence(
            tx,
            &CoordinationScope::Platform,
            &lock_id,
            RESOURCE_KEY,
            token,
        )
        .await
        .map_err(Self::fence_error)
    }

    async fn lock_head(
        tx: &mut Transaction<'_, Postgres>,
        authority_key: &str,
        fencing_epoch: u64,
    ) -> Result<sqlx::postgres::PgRow, AppError> {
        sqlx::query(
            "INSERT INTO eghil_runtime_activation_heads (authority_key,event_sequence,fencing_epoch,status) \
             VALUES ($1,0,$2,'empty') ON CONFLICT (authority_key) DO NOTHING",
        )
        .bind(authority_key)
        .bind(to_i64(fencing_epoch, "fencing epoch")?)
        .execute(&mut **tx)
        .await
        .map_err(|error| Self::db_error("create runtime activation head", error))?;

        sqlx::query(
            "SELECT authority_key,event_sequence,highest_generation,fencing_epoch,active_generation,active_sha256,active_activation_id, \
             pending_activation_id,pending_fencing_epoch,pending_generation,pending_sha256, \
             pending_expected_generation,pending_expected_sha256,status \
             FROM eghil_runtime_activation_heads WHERE authority_key=$1 FOR UPDATE",
        )
        .bind(authority_key)
        .fetch_one(&mut **tx)
        .await
        .map_err(|error| Self::db_error("lock runtime activation head", error))
    }

    fn decode_state(row: &sqlx::postgres::PgRow) -> Result<RuntimeActivationState, AppError> {
        let authority_key: String = row
            .try_get("authority_key")
            .map_err(|e| Self::db_error("decode activation authority key", e))?;
        let event_sequence: i64 = row
            .try_get("event_sequence")
            .map_err(|e| Self::db_error("decode activation event sequence", e))?;
        let highest_generation: i64 = row
            .try_get("highest_generation")
            .map_err(|e| Self::db_error("decode highest activation generation", e))?;
        let fencing_epoch: i64 = row
            .try_get("fencing_epoch")
            .map_err(|e| Self::db_error("decode activation fencing epoch", e))?;
        let active_generation: Option<i64> = row
            .try_get("active_generation")
            .map_err(|e| Self::db_error("decode active generation", e))?;
        let active_sha256: Option<String> = row
            .try_get("active_sha256")
            .map_err(|e| Self::db_error("decode active digest", e))?;
        let active_activation_id: Option<Uuid> = row
            .try_get("active_activation_id")
            .map_err(|e| Self::db_error("decode active activation id", e))?;
        let pending_activation_id: Option<Uuid> = row
            .try_get("pending_activation_id")
            .map_err(|e| Self::db_error("decode pending activation id", e))?;
        let pending_fencing_epoch: Option<i64> = row
            .try_get("pending_fencing_epoch")
            .map_err(|e| Self::db_error("decode pending fencing epoch", e))?;
        let pending_generation: Option<i64> = row
            .try_get("pending_generation")
            .map_err(|e| Self::db_error("decode pending generation", e))?;
        let pending_sha256: Option<String> = row
            .try_get("pending_sha256")
            .map_err(|e| Self::db_error("decode pending digest", e))?;
        let pending_expected_generation: Option<i64> =
            row.try_get("pending_expected_generation")
                .map_err(|e| Self::db_error("decode expected generation", e))?;
        let pending_expected_sha256: Option<String> = row
            .try_get("pending_expected_sha256")
            .map_err(|e| Self::db_error("decode expected digest", e))?;

        let active = match (active_generation, active_sha256, active_activation_id) {
            (None, None, None) => None,
            (Some(generation), Some(sha256), Some(_)) => Some(RuntimeGenerationRef {
                generation: from_i64(generation, "active generation")?,
                sha256,
            }),
            _ => {
                return Err(AppError::persistence(
                    "activation head has a partial active identity",
                ))
            }
        };
        let pending = match (
            pending_activation_id,
            pending_fencing_epoch,
            pending_generation,
            pending_sha256,
        ) {
            (None, None, None, None) => {
                if pending_expected_generation.is_some() || pending_expected_sha256.is_some() {
                    return Err(AppError::persistence(
                        "activation head has orphaned pending preconditions",
                    ));
                }
                None
            }
            (Some(activation_id), Some(epoch), Some(generation), Some(sha256)) => {
                let expected_active = match (pending_expected_generation, pending_expected_sha256) {
                    (None, None) => None,
                    (Some(expected_generation), Some(expected_sha256)) => {
                        Some(RuntimeGenerationRef {
                            generation: from_i64(
                                expected_generation,
                                "expected active generation",
                            )?,
                            sha256: expected_sha256,
                        })
                    }
                    _ => {
                        return Err(AppError::persistence(
                            "activation head has a partial expected-active identity",
                        ))
                    }
                };
                Some(RuntimeActivationIntent {
                    authority_key: authority_key.clone(),
                    activation_id,
                    fencing_epoch: from_i64(epoch, "pending fencing epoch")?,
                    target: RuntimeGenerationRef {
                        generation: from_i64(generation, "pending generation")?,
                        sha256,
                    },
                    expected_active,
                })
            }
            _ => {
                return Err(AppError::persistence(
                    "activation head has a partial pending identity",
                ))
            }
        };
        let highest_generation = from_i64(highest_generation, "highest activation generation")?;
        if active
            .as_ref()
            .is_some_and(|generation| generation.generation > highest_generation)
            || pending
                .as_ref()
                .is_some_and(|intent| intent.target.generation > highest_generation)
        {
            return Err(AppError::persistence(
                "activation generation high-water mark is behind active or pending generation",
            ));
        }
        let status = if pending.is_some() {
            RuntimeActivationStatus::Prepared
        } else if active.is_some() {
            RuntimeActivationStatus::Active
        } else {
            RuntimeActivationStatus::Empty
        };
        let stored_status: String = row
            .try_get("status")
            .map_err(|e| Self::db_error("decode activation status", e))?;
        let expected_status = match status {
            RuntimeActivationStatus::Empty => "empty",
            RuntimeActivationStatus::Prepared => "prepared",
            RuntimeActivationStatus::Active => "active",
        };
        if stored_status != expected_status {
            return Err(AppError::persistence(format!(
                "activation head projection is inconsistent: stored status {stored_status}, derived status {expected_status}"
            )));
        }
        Ok(RuntimeActivationState {
            authority_key,
            event_sequence: from_i64(event_sequence, "activation event sequence")?,
            highest_generation,
            fencing_epoch: from_i64(fencing_epoch, "activation fencing epoch")?,
            active,
            active_activation_id,
            pending,
            status,
        })
    }

    async fn append_event(
        tx: &mut Transaction<'_, Postgres>,
        authority_key: &str,
        event_sequence: u64,
        activation_id: Uuid,
        event_type: &str,
        fencing_epoch: u64,
        intent_fencing_epoch: u64,
        target: &RuntimeGenerationRef,
        expected_active: Option<&RuntimeGenerationRef>,
        reason_code: Option<&str>,
    ) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO eghil_runtime_activation_events \
             (authority_key,event_sequence,activation_id,event_type,fencing_epoch,intent_fencing_epoch, \
              target_generation,target_sha256,expected_generation,expected_sha256,reason_code) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
        )
        .bind(authority_key)
        .bind(to_i64(event_sequence, "activation event sequence")?)
        .bind(activation_id)
        .bind(event_type)
        .bind(to_i64(fencing_epoch, "event fencing epoch")?)
        .bind(to_i64(intent_fencing_epoch, "intent fencing epoch")?)
        .bind(to_i64(target.generation, "target generation")?)
        .bind(&target.sha256)
        .bind(expected_active.map(|value| to_i64(value.generation, "expected generation")).transpose()?)
        .bind(expected_active.map(|value| value.sha256.as_str()))
        .bind(reason_code)
        .execute(&mut **tx)
        .await
        .map_err(|error| Self::db_error("append runtime activation event", error))?;
        Ok(())
    }

    async fn read_locked(
        tx: &mut Transaction<'_, Postgres>,
        authority_key: &str,
    ) -> Result<RuntimeActivationState, AppError> {
        let row = sqlx::query(
            "SELECT authority_key,event_sequence,highest_generation,fencing_epoch,active_generation,active_sha256,active_activation_id, \
             pending_activation_id,pending_fencing_epoch,pending_generation,pending_sha256, \
             pending_expected_generation,pending_expected_sha256,status \
             FROM eghil_runtime_activation_heads WHERE authority_key=$1 FOR UPDATE",
        )
        .bind(authority_key)
        .fetch_one(&mut **tx)
        .await
        .map_err(|error| Self::db_error("read locked runtime activation head", error))?;
        let state = Self::decode_state(&row)?;
        Self::validate_projection(tx, &state).await?;
        Ok(state)
    }
}

fn to_i64(value: u64, name: &str) -> Result<i64, AppError> {
    i64::try_from(value).map_err(|_| AppError::validation(format!("{name} exceeds SQL BIGINT")))
}

fn from_i64(value: i64, name: &str) -> Result<u64, AppError> {
    u64::try_from(value)
        .map_err(|_| AppError::persistence(format!("database contains invalid {name}")))
}

impl PgRuntimeActivationAuthority {
    async fn validate_projection(
        tx: &mut Transaction<'_, Postgres>,
        state: &RuntimeActivationState,
    ) -> Result<(), AppError> {
        let sql =
            "SELECT event_sequence,activation_id,event_type,fencing_epoch,intent_fencing_epoch, \
                   target_generation,target_sha256,expected_generation,expected_sha256 \
                   FROM eghil_runtime_activation_events WHERE authority_key=$1 \
                   ORDER BY event_sequence DESC LIMIT 1";
        let (event_count, first_sequence, last_sequence): (i64, Option<i64>, Option<i64>) = sqlx::query_as(
            "SELECT COUNT(*), MIN(event_sequence), MAX(event_sequence) FROM eghil_runtime_activation_events WHERE authority_key = $1",
        )
            .bind(&state.authority_key)
            .fetch_one(&mut **tx)
            .await
            .map_err(|error| Self::db_error("validate activation event continuity", error))?;
        if event_count != to_i64(state.event_sequence, "activation event sequence")?
            || (state.event_sequence == 0 && (first_sequence.is_some() || last_sequence.is_some()))
            || (state.event_sequence > 0
                && (first_sequence != Some(1)
                    || last_sequence
                        != Some(to_i64(state.event_sequence, "activation event sequence")?)))
        {
            return Err(AppError::persistence(
                "runtime activation event history is incomplete or discontinuous",
            ));
        }
        if state.event_sequence == 0 {
            if state.fencing_epoch != 0
                || state.highest_generation != 0
                || state.active.is_some()
                || state.pending.is_some()
                || state.active_activation_id.is_some()
                || state.status != RuntimeActivationStatus::Empty
            {
                return Err(AppError::persistence(
                    "runtime activation head has state but no event history",
                ));
            }
            return Ok(());
        }
        let row = sqlx::query(sql)
            .bind(&state.authority_key)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|error| Self::db_error("validate activation event projection", error))?
            .ok_or_else(|| {
                AppError::persistence("runtime activation head references an absent event")
            })?;
        let sequence: i64 = row
            .try_get("event_sequence")
            .map_err(|e| Self::db_error("decode latest event sequence", e))?;
        let activation_id: Uuid = row
            .try_get("activation_id")
            .map_err(|e| Self::db_error("decode latest event activation id", e))?;
        let event_type: String = row
            .try_get("event_type")
            .map_err(|e| Self::db_error("decode latest event type", e))?;
        let fencing_epoch: i64 = row
            .try_get("fencing_epoch")
            .map_err(|e| Self::db_error("decode latest event fence", e))?;
        let intent_epoch: i64 = row
            .try_get("intent_fencing_epoch")
            .map_err(|e| Self::db_error("decode latest event intent fence", e))?;
        let target_generation: i64 = row
            .try_get("target_generation")
            .map_err(|e| Self::db_error("decode latest target generation", e))?;
        let target_sha256: String = row
            .try_get("target_sha256")
            .map_err(|e| Self::db_error("decode latest target digest", e))?;
        let expected_generation: Option<i64> = row
            .try_get("expected_generation")
            .map_err(|e| Self::db_error("decode latest expected generation", e))?;
        let expected_sha256: Option<String> = row
            .try_get("expected_sha256")
            .map_err(|e| Self::db_error("decode latest expected digest", e))?;
        if from_i64(sequence, "latest event sequence")? != state.event_sequence
            || from_i64(fencing_epoch, "latest event fencing epoch")? != state.fencing_epoch
            || intent_epoch <= 0
            || intent_epoch > fencing_epoch
        {
            return Err(AppError::persistence(
                "runtime activation head sequence or fence does not match its latest event",
            ));
        }
        let intent_epoch_u64 = from_i64(intent_epoch, "latest intent fencing epoch")?;
        let target = RuntimeGenerationRef {
            generation: from_i64(target_generation, "latest target generation")?,
            sha256: target_sha256,
        };
        if target.generation != state.highest_generation {
            return Err(AppError::persistence(
                "activation generation high-water mark disagrees with latest event",
            ));
        }
        let expected = match (expected_generation, expected_sha256) {
            (None, None) => None,
            (Some(generation), Some(sha256)) => Some(RuntimeGenerationRef {
                generation: from_i64(generation, "latest expected generation")?,
                sha256,
            }),
            _ => {
                return Err(AppError::persistence(
                    "latest runtime activation event has a partial expected identity",
                ))
            }
        };
        let valid = match state.status {
            RuntimeActivationStatus::Prepared => state.pending.as_ref().is_some_and(|pending| {
                event_type == "prepared"
                    && pending.activation_id == activation_id
                    && pending.fencing_epoch == intent_epoch_u64
                    && pending.target == target
                    && pending.expected_active == expected
            }),
            RuntimeActivationStatus::Active if event_type == "activated" => {
                state.active_activation_id == Some(activation_id)
                    && state.active.as_ref() == Some(&target)
            }
            RuntimeActivationStatus::Active if event_type == "rejected" => state.active == expected,
            RuntimeActivationStatus::Empty => {
                event_type == "rejected" && expected.is_none() && state.active.is_none()
            }
            _ => false,
        };
        if !valid {
            return Err(AppError::persistence(
                "runtime activation head disagrees with its latest append-only event",
            ));
        }
        Ok(())
    }
}

impl RuntimeActivationAuthority for PgRuntimeActivationAuthority {
    fn read<'a>(
        &'a self,
        authority_key: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeActivationState>, AppError>> {
        Box::pin(async move {
            validate_authority_key(authority_key)?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|error| Self::db_error("begin runtime activation read", error))?;
            let role: String = sqlx::query_scalar("SELECT current_user")
                .fetch_one(&mut *tx)
                .await
                .map_err(|error| {
                    Self::db_error("verify PostgreSQL activation authority role", error)
                })?;
            if role != "eghil_platform" {
                return Err(AppError::denied(
                    "runtime activation reads require the eghil_platform role",
                ));
            }
            let row = sqlx::query(
                "SELECT authority_key,event_sequence,highest_generation,fencing_epoch,active_generation,active_sha256,active_activation_id, \
                 pending_activation_id,pending_fencing_epoch,pending_generation,pending_sha256, \
                 pending_expected_generation,pending_expected_sha256,status \
                 FROM eghil_runtime_activation_heads WHERE authority_key=$1 FOR SHARE",
            )
            .bind(authority_key)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|error| Self::db_error("read runtime activation head", error))?;
            let state = row.as_ref().map(Self::decode_state).transpose()?;
            if let Some(state) = &state {
                Self::validate_projection(&mut tx, state).await?;
            }
            tx.commit()
                .await
                .map_err(|error| Self::db_error("commit runtime activation read", error))?;
            Ok(state)
        })
    }

    fn prepare<'a>(
        &'a self,
        intent: RuntimeActivationIntent,
    ) -> BoxFuture<'a, Result<RuntimeActivationState, AppError>> {
        Box::pin(async move {
            intent.validate()?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|error| Self::db_error("begin activation prepare", error))?;
            Self::validate_fence(&mut tx, &intent.authority_key, intent.fencing_epoch).await?;
            let row = Self::lock_head(&mut tx, &intent.authority_key, intent.fencing_epoch).await?;
            let state = Self::decode_state(&row)?;

            if let Some(pending) = &state.pending {
                if pending == &intent {
                    tx.commit().await.map_err(|error| {
                        Self::db_error("commit idempotent activation prepare", error)
                    })?;
                    return Ok(state);
                }
                return Err(AppError::conflict(
                    "another runtime activation intent is already pending",
                ));
            }
            let prior_prepare = sqlx::query(
                "SELECT intent_fencing_epoch,target_generation,target_sha256,expected_generation,expected_sha256 \
                 FROM eghil_runtime_activation_events WHERE authority_key=$1 AND activation_id=$2 AND event_type='prepared'",
            )
            .bind(&intent.authority_key)
            .bind(intent.activation_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|error| Self::db_error("check prior activation preparation", error))?;
            if let Some(prior) = prior_prepare {
                let prior_epoch: i64 = prior
                    .try_get("intent_fencing_epoch")
                    .map_err(|e| Self::db_error("decode prior intent epoch", e))?;
                let prior_generation: i64 = prior
                    .try_get("target_generation")
                    .map_err(|e| Self::db_error("decode prior target generation", e))?;
                let prior_hash: String = prior
                    .try_get("target_sha256")
                    .map_err(|e| Self::db_error("decode prior target digest", e))?;
                let prior_expected_generation: Option<i64> =
                    prior
                        .try_get("expected_generation")
                        .map_err(|e| Self::db_error("decode prior expected generation", e))?;
                let prior_expected_hash: Option<String> = prior
                    .try_get("expected_sha256")
                    .map_err(|e| Self::db_error("decode prior expected digest", e))?;
                let exact = prior_epoch == to_i64(intent.fencing_epoch, "fencing epoch")?
                    && prior_generation == to_i64(intent.target.generation, "target generation")?
                    && prior_hash == intent.target.sha256
                    && prior_expected_generation
                        == intent
                            .expected_active
                            .as_ref()
                            .map(|value| to_i64(value.generation, "expected active generation"))
                            .transpose()?
                    && prior_expected_hash.as_deref()
                        == intent
                            .expected_active
                            .as_ref()
                            .map(|value| value.sha256.as_str());
                if !exact {
                    return Err(AppError::conflict(
                        "activation id was already used with a different intent payload",
                    ));
                }
                if state.active_activation_id == Some(intent.activation_id)
                    && state.active.as_ref() == Some(&intent.target)
                {
                    tx.commit().await.map_err(|error| {
                        Self::db_error("commit idempotent active activation read", error)
                    })?;
                    return Ok(state);
                }
                return Err(AppError::conflict(
                    "activation id has already been resolved and cannot be prepared again",
                ));
            }
            let reused: Option<i64> = sqlx::query_scalar(
                "SELECT event_sequence FROM eghil_runtime_activation_events WHERE authority_key=$1 AND activation_id=$2 LIMIT 1",
            )
            .bind(&intent.authority_key)
            .bind(intent.activation_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|error| Self::db_error("check activation idempotency", error))?;
            if reused.is_some() {
                return Err(AppError::conflict(
                    "activation id was already used by another runtime transition",
                ));
            }
            if state.active != intent.expected_active {
                return Err(AppError::conflict("runtime activation compare-and-swap precondition does not match the active generation"));
            }
            if intent.target.generation <= state.highest_generation {
                return Err(AppError::conflict("runtime generation number has already been reserved; allocate a strictly higher generation even after rejection"));
            }
            if intent.fencing_epoch < state.fencing_epoch {
                return Err(AppError::conflict(
                    "activation fencing epoch is older than the durable authority head",
                ));
            }
            let next_sequence = state.event_sequence.checked_add(1).ok_or_else(|| {
                AppError::persistence("runtime activation event sequence exhausted")
            })?;
            Self::append_event(
                &mut tx,
                &intent.authority_key,
                next_sequence,
                intent.activation_id,
                "prepared",
                intent.fencing_epoch,
                intent.fencing_epoch,
                &intent.target,
                intent.expected_active.as_ref(),
                None,
            )
            .await?;
            sqlx::query(
                "UPDATE eghil_runtime_activation_heads SET event_sequence=$2,highest_generation=$3,fencing_epoch=$4,status='prepared', \
                 pending_activation_id=$5,pending_fencing_epoch=$4,pending_generation=$6,pending_sha256=$7, \
                 pending_expected_generation=$8,pending_expected_sha256=$9,updated_at=clock_timestamp() \
                 WHERE authority_key=$1",
            )
            .bind(&intent.authority_key)
            .bind(to_i64(next_sequence, "activation event sequence")?)
            .bind(to_i64(intent.target.generation, "highest activation generation")?)
            .bind(to_i64(intent.fencing_epoch, "fencing epoch")?)
            .bind(intent.activation_id)
            .bind(to_i64(intent.target.generation, "target generation")?)
            .bind(&intent.target.sha256)
            .bind(intent.expected_active.as_ref().map(|value| to_i64(value.generation, "expected active generation")).transpose()?)
            .bind(intent.expected_active.as_ref().map(|value| value.sha256.as_str()))
            .execute(&mut *tx)
            .await
            .map_err(|error| Self::db_error("persist prepared runtime activation", error))?;
            let state = Self::read_locked(&mut tx, &intent.authority_key).await?;
            tx.commit()
                .await
                .map_err(|error| Self::db_error("commit prepared runtime activation", error))?;
            Ok(state)
        })
    }

    fn commit<'a>(
        &'a self,
        authority_key: &'a str,
        activation_id: Uuid,
        fencing_epoch: u64,
    ) -> BoxFuture<'a, Result<RuntimeActivationState, AppError>> {
        Box::pin(async move {
            validate_authority_key(authority_key)?;
            if activation_id.is_nil() {
                return Err(AppError::validation("activation id must not be nil"));
            }
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|error| Self::db_error("begin activation commit", error))?;
            Self::validate_fence(&mut tx, authority_key, fencing_epoch).await?;
            let state = Self::read_locked(&mut tx, authority_key).await?;
            if state.active_activation_id == Some(activation_id) && state.pending.is_none() {
                tx.commit().await.map_err(|error| {
                    Self::db_error("commit idempotent activation result", error)
                })?;
                return Ok(state);
            }
            let pending = state
                .pending
                .as_ref()
                .filter(|pending| pending.activation_id == activation_id)
                .ok_or_else(|| {
                    AppError::conflict("no matching prepared runtime activation exists")
                })?;
            if pending.fencing_epoch != fencing_epoch {
                return Err(AppError::conflict(
                    "prepared activation belongs to a different fencing epoch",
                ));
            }
            if state.active != pending.expected_active {
                return Err(AppError::conflict(
                    "active generation changed after activation was prepared",
                ));
            }
            // KF18 cutover barrier: prepare stops admission-lease renewal. The
            // head row is already FOR UPDATE, so no acquire/renew can race this
            // check; commit waits until every incumbent node's DB-clock lease
            // has expired or been explicitly released.
            if let Some(incumbent_activation_id) = state.active_activation_id {
                let live_leases: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM eghil_runtime_serving_admission_leases WHERE authority_key=$1 AND activation_id=$2 AND lease_expires_at > clock_timestamp()",
                ).bind(authority_key).bind(incumbent_activation_id).fetch_one(&mut *tx).await
                    .map_err(|error| Self::db_error("check incumbent serving admission leases before cutover", error))?;
                if live_leases > 0 {
                    return Err(AppError::conflict("serving nodes still hold live admission leases; wait for drain/expiry before committing the new generation"));
                }
            }
            // KF19 fleet barrier: after the legacy bridge has been irreversibly
            // sealed, every inventory mutation must be re-attested and every
            // serving/draining/unknown member must be drained before cutover.
            let fleet_head: Option<(bool, bool)> = sqlx::query_as(
                "SELECT legacy_bridge_sealed,inventory_complete FROM eghil_runtime_fleet_heads WHERE authority_key=$1 FOR UPDATE"
            ).bind(authority_key).fetch_optional(&mut *tx).await
                .map_err(|error| Self::db_error("lock KF19 fleet head before activation cutover", error))?;
            if let Some((sealed, inventory_complete)) = fleet_head {
                if sealed {
                    if !inventory_complete {
                        return Err(AppError::conflict("KF19 expected-node inventory changed after sealing; complete serving enrollment and re-attest the inventory before activation cutover"));
                    }
                    let unsafe_members: i64 = sqlx::query_scalar(
                        "SELECT COUNT(*) FROM eghil_runtime_fleet_members WHERE authority_key=$1 AND status NOT IN ('enrolled','drained','retired')"
                    ).bind(authority_key).fetch_one(&mut *tx).await
                        .map_err(|error| Self::db_error("check KF19 fleet drain barrier before activation cutover", error))?;
                    if unsafe_members > 0 {
                        return Err(AppError::conflict("KF19 fleet has serving, draining, expected or quarantined members; drain or resolve every member before activation cutover"));
                    }
                    let untrusted_enrolled: i64 = sqlx::query_scalar(
                        "SELECT COUNT(*) FROM eghil_runtime_fleet_members m WHERE m.authority_key=$1 AND m.status='enrolled' AND NOT EXISTS (SELECT 1 FROM eghil_runtime_fleet_host_attestations a JOIN eghil_runtime_fleet_trust_policies p ON p.authority_key=a.authority_key JOIN eghil_runtime_fleet_expected_host_identities eb ON eb.authority_key=a.authority_key AND eb.node_id=a.node_id AND eb.identity_epoch=a.host_identity_epoch AND eb.host_identity_issuer=a.host_identity_issuer AND eb.host_identity_sha256=a.host_identity_sha256 WHERE a.authority_key=m.authority_key AND a.node_id=m.node_id AND a.node_incarnation_id=m.node_incarnation_id AND a.capabilities_sha256=m.capabilities_sha256 AND a.trust_root_sha256=p.trust_root_sha256 AND a.policy_epoch=p.policy_epoch AND a.protocol_version>=p.minimum_protocol_version AND a.expires_at>clock_timestamp() AND a.issued_at<=clock_timestamp()+make_interval(secs=>p.clock_skew_allowance_ms/1000.0) AND a.issued_at>=clock_timestamp()-make_interval(secs=>(p.max_attestation_age_ms+p.clock_skew_allowance_ms)/1000.0) AND (NOT p.require_hardware_backed OR a.hardware_backed) AND a.host_identity_issuer=ANY(p.allowed_identity_issuers) AND (p.required_runtime_measurement_sha256 IS NULL OR a.runtime_measurement_sha256=p.required_runtime_measurement_sha256))"
                    ).bind(authority_key).fetch_one(&mut *tx).await
                        .map_err(|error| Self::db_error("check KF20 host trust before activation cutover", error))?;
                    if untrusted_enrolled > 0 {
                        return Err(AppError::conflict("KF20 activation cutover requires a fresh policy-current host attestation for every enrolled fleet member"));
                    }
                }
            }
            let next_sequence = state.event_sequence.checked_add(1).ok_or_else(|| {
                AppError::persistence("runtime activation event sequence exhausted")
            })?;
            Self::append_event(
                &mut tx,
                authority_key,
                next_sequence,
                activation_id,
                "activated",
                fencing_epoch,
                pending.fencing_epoch,
                &pending.target,
                pending.expected_active.as_ref(),
                None,
            )
            .await?;
            sqlx::query(
                "UPDATE eghil_runtime_activation_heads SET event_sequence=$2,fencing_epoch=$3,status='active', \
                 active_generation=$4,active_sha256=$5,active_activation_id=$6, \
                 pending_activation_id=NULL,pending_fencing_epoch=NULL,pending_generation=NULL,pending_sha256=NULL, \
                 pending_expected_generation=NULL,pending_expected_sha256=NULL,updated_at=clock_timestamp() \
                 WHERE authority_key=$1",
            )
            .bind(authority_key)
            .bind(to_i64(next_sequence, "activation event sequence")?)
            .bind(to_i64(fencing_epoch, "fencing epoch")?)
            .bind(to_i64(pending.target.generation, "target generation")?)
            .bind(&pending.target.sha256)
            .bind(activation_id)
            .execute(&mut *tx)
            .await
            .map_err(|error| Self::db_error("commit authoritative active generation", error))?;
            let state = Self::read_locked(&mut tx, authority_key).await?;
            tx.commit().await.map_err(|error| {
                Self::db_error("commit authoritative activation transaction", error)
            })?;
            Ok(state)
        })
    }

    fn reject<'a>(
        &'a self,
        authority_key: &'a str,
        activation_id: Uuid,
        fencing_epoch: u64,
        reason_code: &'a str,
    ) -> BoxFuture<'a, Result<RuntimeActivationState, AppError>> {
        Box::pin(async move {
            validate_authority_key(authority_key)?;
            validate_reason_code(reason_code)?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|error| Self::db_error("begin activation rejection", error))?;
            Self::validate_fence(&mut tx, authority_key, fencing_epoch).await?;
            let state = Self::read_locked(&mut tx, authority_key).await?;
            let pending = state
                .pending
                .as_ref()
                .filter(|pending| pending.activation_id == activation_id)
                .ok_or_else(|| {
                    AppError::conflict("no matching prepared activation exists to reject")
                })?;
            if pending.fencing_epoch != fencing_epoch {
                return Err(AppError::conflict(
                    "only the prepared activation's live fencing epoch may reject it",
                ));
            }
            let result =
                Self::finish_rejection(&mut tx, &state, pending, fencing_epoch, reason_code)
                    .await?;
            tx.commit()
                .await
                .map_err(|error| Self::db_error("commit runtime activation rejection", error))?;
            Ok(result)
        })
    }

    fn abandon_stale<'a>(
        &'a self,
        authority_key: &'a str,
        activation_id: Uuid,
        fencing_epoch: u64,
    ) -> BoxFuture<'a, Result<RuntimeActivationState, AppError>> {
        Box::pin(async move {
            validate_authority_key(authority_key)?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|error| Self::db_error("begin stale activation abandonment", error))?;
            Self::validate_fence(&mut tx, authority_key, fencing_epoch).await?;
            let state = Self::read_locked(&mut tx, authority_key).await?;
            let pending = state
                .pending
                .as_ref()
                .filter(|pending| pending.activation_id == activation_id)
                .ok_or_else(|| {
                    AppError::conflict("no matching prepared activation exists to abandon")
                })?;
            if fencing_epoch <= pending.fencing_epoch {
                return Err(AppError::conflict(
                    "only a strictly newer fencing epoch may abandon a stale activation",
                ));
            }
            let result = Self::finish_rejection(
                &mut tx,
                &state,
                pending,
                fencing_epoch,
                "stale_leader_abandoned",
            )
            .await?;
            tx.commit().await.map_err(|error| {
                Self::db_error("commit stale runtime activation abandonment", error)
            })?;
            Ok(result)
        })
    }
}

impl PgRuntimeActivationAuthority {
    async fn finish_rejection(
        tx: &mut Transaction<'_, Postgres>,
        state: &RuntimeActivationState,
        pending: &RuntimeActivationIntent,
        fencing_epoch: u64,
        reason_code: &str,
    ) -> Result<RuntimeActivationState, AppError> {
        let next_sequence = state
            .event_sequence
            .checked_add(1)
            .ok_or_else(|| AppError::persistence("runtime activation event sequence exhausted"))?;
        Self::append_event(
            tx,
            &state.authority_key,
            next_sequence,
            pending.activation_id,
            "rejected",
            fencing_epoch,
            pending.fencing_epoch,
            &pending.target,
            pending.expected_active.as_ref(),
            Some(reason_code),
        )
        .await?;
        sqlx::query(
            "UPDATE eghil_runtime_activation_heads SET event_sequence=$2,fencing_epoch=$3, \
             status=CASE WHEN active_generation IS NULL THEN 'empty' ELSE 'active' END, \
             pending_activation_id=NULL,pending_fencing_epoch=NULL,pending_generation=NULL,pending_sha256=NULL, \
             pending_expected_generation=NULL,pending_expected_sha256=NULL,updated_at=clock_timestamp() \
             WHERE authority_key=$1",
        )
        .bind(&state.authority_key)
        .bind(to_i64(next_sequence, "activation event sequence")?)
        .bind(to_i64(fencing_epoch, "fencing epoch")?)
        .execute(&mut **tx)
        .await
        .map_err(|error| Self::db_error("persist runtime activation rejection", error))?;
        let result = Self::read_locked(tx, &state.authority_key).await?;
        Ok(result)
    }
}

fn validate_reason_code(value: &str) -> Result<(), AppError> {
    if value.is_empty()
        || value.len() > 64
        || !value.is_ascii()
        || !value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
    {
        return Err(AppError::validation(
            "activation rejection reason must be a 1..64 character lowercase identifier",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authority_lock_and_resource_names_are_bounded() {
        assert!(PgRuntimeActivationAuthority::fencing_lock_id("production-eu-1").is_ok());
        assert!(PgRuntimeActivationAuthority::fencing_lock_id(&"x".repeat(161)).is_err());
        assert!(PgRuntimeActivationAuthority::fencing_lock_id("bad\nkey").is_err());
    }

    #[test]
    fn sql_bigint_conversions_are_checked() {
        assert_eq!(to_i64(42, "epoch").unwrap(), 42);
        assert!(to_i64(u64::MAX, "epoch").is_err());
        assert_eq!(from_i64(42, "epoch").unwrap(), 42);
        assert!(from_i64(-1, "epoch").is_err());
    }

    #[test]
    fn rejection_reason_is_a_bounded_identifier() {
        assert!(validate_reason_code("stale_leader_abandoned").is_ok());
        assert!(validate_reason_code("Bad Reason").is_err());
        assert!(validate_reason_code(&"x".repeat(65)).is_err());
    }
}
