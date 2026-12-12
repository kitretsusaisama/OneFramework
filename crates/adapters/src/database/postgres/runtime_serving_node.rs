//! PostgreSQL durable serving-node projection and append-only event ledger (KF18).

use eghil_contracts::{
    validate_node_transition, RuntimeServingNodeIdentity, RuntimeServingNodeLedger,
    RuntimeServingNodeRecord, RuntimeServingNodeStatus, RuntimeServingNodeTransition,
};
use eghil_foundation::{futures::BoxFuture, AppError};
use kernel::digest::ContentDigest;
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

// The wide `sqlx::query_as` row tuple is named here: it is longer than the
// query it describes, and clippy refuses to let it appear inline.
type ServingNodeEventRow = (String, Uuid, Uuid, i64, i64, i64, String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>);

#[derive(Clone)]
pub struct PgRuntimeServingNodeLedger {
    pool: PgPool,
}

impl PgRuntimeServingNodeLedger {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    fn db_error(context: &str, error: impl std::fmt::Display) -> AppError {
        AppError::persistence(format!("{context}: {error}"))
    }

    fn to_i64(value: u64, field: &str) -> Result<i64, AppError> {
        i64::try_from(value)
            .map_err(|_| AppError::validation(format!("{field} exceeds SQL BIGINT")))
    }

    fn from_i64(value: i64, field: &str) -> Result<u64, AppError> {
        u64::try_from(value)
            .map_err(|_| AppError::persistence(format!("database contains invalid {field}")))
    }

    fn payload_sha256(transition: &RuntimeServingNodeTransition) -> Result<String, AppError> {
        let bytes = serde_json::to_vec(transition).map_err(|error| {
            AppError::persistence(format!(
                "serialize serving node idempotency payload: {error}"
            ))
        })?;
        Ok(ContentDigest::of_bytes(&bytes).to_hex())
    }

    fn parse_status(value: &str) -> Result<RuntimeServingNodeStatus, AppError> {
        match value {
            "observed" => Ok(RuntimeServingNodeStatus::Observed),
            "fetching" => Ok(RuntimeServingNodeStatus::Fetching),
            "verified" => Ok(RuntimeServingNodeStatus::Verified),
            "materialized" => Ok(RuntimeServingNodeStatus::Materialized),
            "published" => Ok(RuntimeServingNodeStatus::Published),
            "probing" => Ok(RuntimeServingNodeStatus::Probing),
            "ready" => Ok(RuntimeServingNodeStatus::Ready),
            "serving" => Ok(RuntimeServingNodeStatus::Serving),
            "failed" => Ok(RuntimeServingNodeStatus::Failed),
            "uncertain" => Ok(RuntimeServingNodeStatus::Uncertain),
            "superseded" => Ok(RuntimeServingNodeStatus::Superseded),
            _ => Err(AppError::persistence(
                "database contains an unknown serving node status",
            )),
        }
    }

    fn decode_record(row: &sqlx::postgres::PgRow) -> Result<RuntimeServingNodeRecord, AppError> {
        let authority_key: String = row
            .try_get("authority_key")
            .map_err(|e| Self::db_error("decode serving node authority", e))?;
        let node_id: String = row
            .try_get("node_id")
            .map_err(|e| Self::db_error("decode serving node id", e))?;
        let status: String = row
            .try_get("status")
            .map_err(|e| Self::db_error("decode serving node status", e))?;
        let identity = RuntimeServingNodeIdentity {
            authority_key,
            node_id,
            node_incarnation_id: row
                .try_get("node_incarnation_id")
                .map_err(|e| Self::db_error("decode node incarnation", e))?,
            activation_id: row
                .try_get("activation_id")
                .map_err(|e| Self::db_error("decode node activation", e))?,
            authority_event_sequence: Self::from_i64(
                row.try_get("authority_event_sequence")
                    .map_err(|e| Self::db_error("decode authority sequence", e))?,
                "authority event sequence",
            )?,
            fencing_epoch: Self::from_i64(
                row.try_get("fencing_epoch")
                    .map_err(|e| Self::db_error("decode node fence", e))?,
                "serving node fencing epoch",
            )?,
            generation: eghil_contracts::RuntimeGenerationRef {
                generation: Self::from_i64(
                    row.try_get("generation")
                        .map_err(|e| Self::db_error("decode node generation", e))?,
                    "serving generation",
                )?,
                sha256: row
                    .try_get("manifest_sha256")
                    .map_err(|e| Self::db_error("decode node manifest digest", e))?,
            },
        };
        identity.validate()?;
        Ok(RuntimeServingNodeRecord {
            identity,
            status: Self::parse_status(&status)?,
            state_sequence: Self::from_i64(
                row.try_get("state_sequence")
                    .map_err(|e| Self::db_error("decode node state sequence", e))?,
                "serving node state sequence",
            )?,
            runtime_snapshot_sha256: row
                .try_get("runtime_snapshot_sha256")
                .map_err(|e| Self::db_error("decode runtime snapshot digest", e))?,
            executable_bundle_sha256: row
                .try_get("executable_bundle_sha256")
                .map_err(|e| Self::db_error("decode executable bundle digest", e))?,
            verification_report_sha256: row
                .try_get("verification_report_sha256")
                .map_err(|e| Self::db_error("decode verification report digest", e))?,
            readiness_report_sha256: row
                .try_get("readiness_report_sha256")
                .map_err(|e| Self::db_error("decode readiness report digest", e))?,
            failure_code: row
                .try_get("failure_code")
                .map_err(|e| Self::db_error("decode serving node failure code", e))?,
        })
    }

    async fn read_locked(
        tx: &mut Transaction<'_, Postgres>,
        authority_key: &str,
        node_id: &str,
    ) -> Result<Option<RuntimeServingNodeRecord>, AppError> {
        let row = sqlx::query(
            "SELECT authority_key,node_id,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,status,state_sequence,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code FROM eghil_runtime_serving_nodes WHERE authority_key=$1 AND node_id=$2 FOR UPDATE"
        ).bind(authority_key).bind(node_id).fetch_optional(&mut **tx).await
            .map_err(|e| Self::db_error("lock serving node projection", e))?;
        let record = row.as_ref().map(Self::decode_record).transpose()?;
        if let Some(record) = &record {
            let (count, first, last): (i64, Option<i64>, Option<i64>) = sqlx::query_as(
                "SELECT COUNT(*),MIN(state_sequence),MAX(state_sequence) FROM eghil_runtime_serving_node_events WHERE authority_key=$1 AND node_id=$2"
            ).bind(authority_key).bind(node_id).fetch_one(&mut **tx).await
                .map_err(|e| Self::db_error("validate serving node event continuity", e))?;
            if Self::from_i64(count, "node event count")? != record.state_sequence
                || first != Some(1)
                || last != Some(Self::to_i64(record.state_sequence, "node state sequence")?)
            {
                return Err(AppError::persistence(
                    "serving node event history is incomplete or discontinuous",
                ));
            }
            let latest: Option<ServingNodeEventRow> = sqlx::query_as(
                "SELECT status,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code FROM eghil_runtime_serving_node_events WHERE authority_key=$1 AND node_id=$2 AND state_sequence=$3"
            ).bind(authority_key).bind(node_id).bind(Self::to_i64(record.state_sequence, "node state sequence")?)
                .fetch_optional(&mut **tx).await.map_err(|e| Self::db_error("read latest serving node event", e))?;
            let Some((
                status,
                incarnation,
                activation,
                authority_seq,
                fence,
                generation,
                digest,
                snapshot,
                executable,
                verification,
                readiness,
                failure,
            )) = latest
            else {
                return Err(AppError::persistence(
                    "serving node projection has no matching immutable event",
                ));
            };
            if status != record.status.as_str()
                || incarnation != record.identity.node_incarnation_id
                || activation != record.identity.activation_id
                || authority_seq
                    != Self::to_i64(
                        record.identity.authority_event_sequence,
                        "authority sequence",
                    )?
                || fence != Self::to_i64(record.identity.fencing_epoch, "fencing epoch")?
                || generation != Self::to_i64(record.identity.generation.generation, "generation")?
                || digest != record.identity.generation.sha256
                || snapshot != record.runtime_snapshot_sha256
                || executable != record.executable_bundle_sha256
                || verification != record.verification_report_sha256
                || readiness != record.readiness_report_sha256
                || failure != record.failure_code
            {
                return Err(AppError::persistence(
                    "serving node projection does not match its latest immutable event",
                ));
            }
        }
        Ok(record)
    }

    async fn validate_authority_head(
        tx: &mut Transaction<'_, Postgres>,
        identity: &RuntimeServingNodeIdentity,
        superseded: bool,
    ) -> Result<(), AppError> {
        let row = sqlx::query(
            "SELECT event_sequence,fencing_epoch,active_generation,active_sha256,active_activation_id,pending_activation_id FROM eghil_runtime_activation_heads WHERE authority_key=$1 FOR SHARE"
        ).bind(&identity.authority_key).fetch_optional(&mut **tx).await
            .map_err(|e| Self::db_error("lock KF17 activation head for serving node mutation", e))?
            .ok_or_else(|| AppError::conflict("serving node authority head does not exist"))?;
        let event_sequence: i64 = row
            .try_get("event_sequence")
            .map_err(|e| Self::db_error("decode authority sequence", e))?;
        let fencing_epoch: i64 = row
            .try_get("fencing_epoch")
            .map_err(|e| Self::db_error("decode authority fence", e))?;
        let generation: Option<i64> = row
            .try_get("active_generation")
            .map_err(|e| Self::db_error("decode active generation", e))?;
        let sha256: Option<String> = row
            .try_get("active_sha256")
            .map_err(|e| Self::db_error("decode active manifest digest", e))?;
        let activation_id: Option<Uuid> = row
            .try_get("active_activation_id")
            .map_err(|e| Self::db_error("decode active activation id", e))?;
        let pending: Option<Uuid> = row
            .try_get("pending_activation_id")
            .map_err(|e| Self::db_error("decode pending activation id", e))?;
        let matches = event_sequence
            >= Self::to_i64(
                identity.authority_event_sequence,
                "authority event sequence",
            )?
            && fencing_epoch >= Self::to_i64(identity.fencing_epoch, "fencing epoch")?
            && generation == Some(Self::to_i64(identity.generation.generation, "generation")?)
            && sha256.as_deref() == Some(identity.generation.sha256.as_str())
            && activation_id == Some(identity.activation_id)
            && pending.is_none();
        if superseded {
            let active_activation_is_different =
                activation_id.is_some_and(|active| active != identity.activation_id);
            let committed_replacement = pending.is_none()
                && active_activation_is_different
                && event_sequence
                    > Self::to_i64(
                        identity.authority_event_sequence,
                        "authority event sequence",
                    )?
                && fencing_epoch > Self::to_i64(identity.fencing_epoch, "fencing epoch")?;
            if !committed_replacement {
                return Err(AppError::conflict(
                    "a node may be superseded only after a different KF17 activation is committed",
                ));
            }
        } else if !matches {
            return Err(AppError::conflict("serving node work is stale: KF17 active head changed or a newer activation is pending"));
        }
        Ok(())
    }

    async fn append_event(
        tx: &mut Transaction<'_, Postgres>,
        transition: &RuntimeServingNodeTransition,
        sequence: u64,
        payload_sha256: &str,
    ) -> Result<(), AppError> {
        let i = &transition.identity;
        sqlx::query(
            "INSERT INTO eghil_runtime_serving_node_events (authority_key,node_id,state_sequence,operation_id,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,status,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code,request_payload_sha256) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17)"
        )
        .bind(&i.authority_key).bind(&i.node_id).bind(Self::to_i64(sequence,"node state sequence")?)
        .bind(transition.operation_id).bind(i.node_incarnation_id).bind(i.activation_id)
        .bind(Self::to_i64(i.authority_event_sequence,"authority event sequence")?)
        .bind(Self::to_i64(i.fencing_epoch,"fencing epoch")?)
        .bind(Self::to_i64(i.generation.generation,"generation")?).bind(&i.generation.sha256)
        .bind(transition.next_status.as_str()).bind(&transition.runtime_snapshot_sha256)
        .bind(&transition.executable_bundle_sha256).bind(&transition.verification_report_sha256)
        .bind(&transition.readiness_report_sha256).bind(&transition.failure_code).bind(payload_sha256)
        .execute(&mut **tx).await.map_err(|e| Self::db_error("append serving node event", e))?;
        Ok(())
    }

    async fn insert_projection(
        tx: &mut Transaction<'_, Postgres>,
        t: &RuntimeServingNodeTransition,
        sequence: u64,
    ) -> Result<(), AppError> {
        let i = &t.identity;
        sqlx::query(
            "INSERT INTO eghil_runtime_serving_nodes (authority_key,node_id,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,status,state_sequence,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code,updated_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,clock_timestamp())"
        ).bind(&i.authority_key).bind(&i.node_id).bind(i.node_incarnation_id).bind(i.activation_id)
        .bind(Self::to_i64(i.authority_event_sequence,"authority event sequence")?)
        .bind(Self::to_i64(i.fencing_epoch,"fencing epoch")?).bind(Self::to_i64(i.generation.generation,"generation")?)
        .bind(&i.generation.sha256).bind(t.next_status.as_str()).bind(Self::to_i64(sequence,"node state sequence")?)
        .bind(&t.runtime_snapshot_sha256).bind(&t.executable_bundle_sha256).bind(&t.verification_report_sha256)
        .bind(&t.readiness_report_sha256).bind(&t.failure_code)
        .execute(&mut **tx).await.map_err(|e| Self::db_error("insert serving node projection", e))?;
        Ok(())
    }

    async fn update_projection(
        tx: &mut Transaction<'_, Postgres>,
        t: &RuntimeServingNodeTransition,
        sequence: u64,
    ) -> Result<(), AppError> {
        let i = &t.identity;
        let result = sqlx::query(
            "UPDATE eghil_runtime_serving_nodes SET node_incarnation_id=$3,activation_id=$4,authority_event_sequence=$5,fencing_epoch=$6,generation=$7,manifest_sha256=$8,status=$9,state_sequence=$10,runtime_snapshot_sha256=$11,executable_bundle_sha256=$12,verification_report_sha256=$13,readiness_report_sha256=$14,failure_code=$15,updated_at=clock_timestamp() WHERE authority_key=$1 AND node_id=$2"
        ).bind(&i.authority_key).bind(&i.node_id).bind(i.node_incarnation_id).bind(i.activation_id)
        .bind(Self::to_i64(i.authority_event_sequence,"authority event sequence")?)
        .bind(Self::to_i64(i.fencing_epoch,"fencing epoch")?).bind(Self::to_i64(i.generation.generation,"generation")?)
        .bind(&i.generation.sha256).bind(t.next_status.as_str()).bind(Self::to_i64(sequence,"node state sequence")?)
        .bind(&t.runtime_snapshot_sha256).bind(&t.executable_bundle_sha256).bind(&t.verification_report_sha256)
        .bind(&t.readiness_report_sha256).bind(&t.failure_code)
        .execute(&mut **tx).await.map_err(|e| Self::db_error("update serving node projection", e))?;
        if result.rows_affected() != 1 {
            return Err(AppError::conflict(
                "serving node projection compare-and-swap lost",
            ));
        }
        Ok(())
    }
}

impl RuntimeServingNodeLedger for PgRuntimeServingNodeLedger {
    fn read<'a>(
        &'a self,
        authority_key: &'a str,
        node_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeServingNodeRecord>, AppError>> {
        Box::pin(async move {
            eghil_contracts::validate_authority_key(authority_key)?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::db_error("begin serving node read", e))?;
            let role: String = sqlx::query_scalar("SELECT current_user")
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| Self::db_error("verify serving node database role", e))?;
            if role != "eghil_platform" {
                return Err(AppError::denied(
                    "serving node ledger requires eghil_platform role",
                ));
            }
            let row = sqlx::query("SELECT authority_key,node_id,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,status,state_sequence,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code FROM eghil_runtime_serving_nodes WHERE authority_key=$1 AND node_id=$2 FOR SHARE")
                .bind(authority_key).bind(node_id).fetch_optional(&mut *tx).await.map_err(|e| Self::db_error("read serving node projection", e))?;
            let record = row.as_ref().map(Self::decode_record).transpose()?;
            if let Some(record) = &record {
                let (count, first, last): (i64, Option<i64>, Option<i64>) = sqlx::query_as("SELECT COUNT(*),MIN(state_sequence),MAX(state_sequence) FROM eghil_runtime_serving_node_events WHERE authority_key=$1 AND node_id=$2").bind(authority_key).bind(node_id).fetch_one(&mut *tx).await.map_err(|e| Self::db_error("validate serving node event history", e))?;
                if Self::from_i64(count, "node event count")? != record.state_sequence
                    || first != Some(1)
                    || last != Some(Self::to_i64(record.state_sequence, "node state sequence")?)
                {
                    return Err(AppError::persistence(
                        "serving node event history is incomplete or discontinuous",
                    ));
                }
                let latest: Option<ServingNodeEventRow> = sqlx::query_as(
                    "SELECT status,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code FROM eghil_runtime_serving_node_events WHERE authority_key=$1 AND node_id=$2 AND state_sequence=$3"
                ).bind(authority_key).bind(node_id).bind(Self::to_i64(record.state_sequence,"node state sequence")?)
                    .fetch_optional(&mut *tx).await.map_err(|e| Self::db_error("read latest serving node event", e))?;
                let Some((
                    status,
                    incarnation,
                    activation,
                    authority_seq,
                    fence,
                    generation,
                    digest,
                    snapshot,
                    executable,
                    verification,
                    readiness,
                    failure,
                )) = latest
                else {
                    return Err(AppError::persistence(
                        "serving node projection has no matching immutable event",
                    ));
                };
                if status != record.status.as_str()
                    || incarnation != record.identity.node_incarnation_id
                    || activation != record.identity.activation_id
                    || authority_seq
                        != Self::to_i64(
                            record.identity.authority_event_sequence,
                            "authority sequence",
                        )?
                    || fence != Self::to_i64(record.identity.fencing_epoch, "fencing epoch")?
                    || generation
                        != Self::to_i64(record.identity.generation.generation, "generation")?
                    || digest != record.identity.generation.sha256
                    || snapshot != record.runtime_snapshot_sha256
                    || executable != record.executable_bundle_sha256
                    || verification != record.verification_report_sha256
                    || readiness != record.readiness_report_sha256
                    || failure != record.failure_code
                {
                    return Err(AppError::persistence(
                        "serving node projection does not match its latest immutable event",
                    ));
                }
            }
            tx.commit()
                .await
                .map_err(|e| Self::db_error("commit serving node read", e))?;
            Ok(record)
        })
    }

    fn transition<'a>(
        &'a self,
        transition: RuntimeServingNodeTransition,
    ) -> BoxFuture<'a, Result<RuntimeServingNodeRecord, AppError>> {
        Box::pin(async move {
            transition.validate()?;
            let payload_sha256 = Self::payload_sha256(&transition)?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::db_error("begin serving node transition", e))?;
            let role: String = sqlx::query_scalar("SELECT current_user")
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| Self::db_error("verify serving node database role", e))?;
            if role != "eghil_platform" {
                return Err(AppError::denied(
                    "serving node transitions require eghil_platform role",
                ));
            }
            // Resolve a retry before checking the latest head: COMMIT may have
            // succeeded even if the acknowledgement was lost and a later KF17
            // event has since changed the authority cursor.
            let prior: Option<(i64, String, Uuid, String)> = sqlx::query_as(
                "SELECT state_sequence,status,node_incarnation_id,request_payload_sha256 FROM eghil_runtime_serving_node_events WHERE authority_key=$1 AND node_id=$2 AND operation_id=$3"
            ).bind(&transition.identity.authority_key).bind(&transition.identity.node_id).bind(transition.operation_id)
                .fetch_optional(&mut *tx).await.map_err(|e| Self::db_error("resolve serving node operation id", e))?;
            if let Some((seq, status, incarnation, stored_payload_sha256)) = prior {
                if status != transition.next_status.as_str()
                    || incarnation != transition.identity.node_incarnation_id
                    || stored_payload_sha256 != payload_sha256
                {
                    return Err(AppError::conflict(
                        "serving node operation id was reused with a different payload",
                    ));
                }
                let row = sqlx::query("SELECT authority_key,node_id,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,status,state_sequence,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code FROM eghil_runtime_serving_nodes WHERE authority_key=$1 AND node_id=$2")
                    .bind(&transition.identity.authority_key).bind(&transition.identity.node_id).fetch_one(&mut *tx).await.map_err(|e| Self::db_error("read idempotent serving node projection", e))?;
                let record = Self::decode_record(&row)?;
                let prior_sequence = Self::from_i64(seq, "idempotent event sequence")?;
                if record.state_sequence < prior_sequence {
                    return Err(AppError::persistence(
                        "serving node projection is behind an existing operation event",
                    ));
                }
                if record.state_sequence != prior_sequence {
                    return Err(AppError::conflict("serving node operation already committed and was superseded by a later state; read the current projection"));
                }
                tx.commit()
                    .await
                    .map_err(|e| Self::db_error("commit idempotent serving node transition", e))?;
                return Ok(record);
            }
            Self::validate_authority_head(
                &mut tx,
                &transition.identity,
                transition.next_status == RuntimeServingNodeStatus::Superseded,
            )
            .await?;

            let current = Self::read_locked(
                &mut tx,
                &transition.identity.authority_key,
                &transition.identity.node_id,
            )
            .await?;
            let identity_changed = current
                .as_ref()
                .is_some_and(|record| record.identity != transition.identity);
            if identity_changed {
                if transition.next_status != RuntimeServingNodeStatus::Observed
                    || transition.expected_state_sequence
                        != current.as_ref().map(|r| r.state_sequence)
                {
                    return Err(AppError::conflict("new serving process incarnation must begin with observed and CAS the prior node state"));
                }
                let lease_live: Option<bool> = sqlx::query_scalar("SELECT lease_expires_at > clock_timestamp() FROM eghil_runtime_serving_admission_leases WHERE authority_key=$1 AND node_id=$2")
                    .bind(&transition.identity.authority_key).bind(&transition.identity.node_id).fetch_optional(&mut *tx).await
                    .map_err(|e| Self::db_error("check prior node admission lease before incarnation takeover", e))?;
                if lease_live == Some(true) {
                    return Err(AppError::conflict(
                        "prior serving node incarnation still owns a live admission lease",
                    ));
                }
                let seq = current
                    .as_ref()
                    .unwrap()
                    .state_sequence
                    .checked_add(1)
                    .ok_or_else(|| {
                        AppError::persistence("serving node state sequence exhausted")
                    })?;
                Self::update_projection(&mut tx, &transition, seq).await?;
                Self::append_event(&mut tx, &transition, seq, &payload_sha256).await?;
                let row = sqlx::query("SELECT authority_key,node_id,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,status,state_sequence,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code FROM eghil_runtime_serving_nodes WHERE authority_key=$1 AND node_id=$2")
                    .bind(&transition.identity.authority_key).bind(&transition.identity.node_id).fetch_one(&mut *tx).await.map_err(|e| Self::db_error("read updated serving node projection", e))?;
                let record = Self::decode_record(&row)?;
                tx.commit()
                    .await
                    .map_err(|e| Self::db_error("commit node incarnation takeover", e))?;
                return Ok(record);
            }

            validate_node_transition(current.as_ref(), &transition)?;
            let mut persisted = transition.clone();
            if let Some(previous) = &current {
                persisted.runtime_snapshot_sha256 = persisted
                    .runtime_snapshot_sha256
                    .or_else(|| previous.runtime_snapshot_sha256.clone());
                persisted.executable_bundle_sha256 = persisted
                    .executable_bundle_sha256
                    .or_else(|| previous.executable_bundle_sha256.clone());
                persisted.verification_report_sha256 = persisted
                    .verification_report_sha256
                    .or_else(|| previous.verification_report_sha256.clone());
                persisted.readiness_report_sha256 = persisted
                    .readiness_report_sha256
                    .or_else(|| previous.readiness_report_sha256.clone());
            }
            persisted.validate()?;
            let sequence = current
                .as_ref()
                .map(|record| {
                    record.state_sequence.checked_add(1).ok_or_else(|| {
                        AppError::persistence("serving node state sequence exhausted")
                    })
                })
                .transpose()?
                .unwrap_or(1);
            if current.is_some() {
                Self::update_projection(&mut tx, &persisted, sequence).await?;
            } else {
                Self::insert_projection(&mut tx, &persisted, sequence).await?;
            }
            Self::append_event(&mut tx, &persisted, sequence, &payload_sha256).await?;
            let row = sqlx::query("SELECT authority_key,node_id,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,status,state_sequence,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code FROM eghil_runtime_serving_nodes WHERE authority_key=$1 AND node_id=$2")
                .bind(&transition.identity.authority_key).bind(&transition.identity.node_id).fetch_one(&mut *tx).await.map_err(|e| Self::db_error("read committed serving node projection", e))?;
            let record = Self::decode_record(&row)?;
            tx.commit()
                .await
                .map_err(|e| Self::db_error("commit serving node transition", e))?;
            Ok(record)
        })
    }
}

