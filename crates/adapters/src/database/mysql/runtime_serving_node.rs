//! MySQL/InnoDB durable serving-node projection and append-only event ledger (KF18).

use eghil_contracts::{
    validate_node_transition, RuntimeServingNodeIdentity, RuntimeServingNodeLedger,
    RuntimeServingNodeRecord, RuntimeServingNodeStatus, RuntimeServingNodeTransition,
};
use eghil_foundation::{futures::BoxFuture, AppError};
use kernel::digest::ContentDigest;
use sqlx::{MySql, MySqlPool, Row, Transaction};
use uuid::Uuid;

// Wide `sqlx::query_as` row tuple, named because it is longer than the query
// that produces it and clippy refuses to let it appear inline.
type ServingNodeEventRow = (String, Uuid, Uuid, i64, i64, i64, String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>);

#[derive(Clone)]
pub struct MySqlRuntimeServingNodeLedger {
    pool: MySqlPool,
}

impl MySqlRuntimeServingNodeLedger {
    pub fn new(pool: MySqlPool) -> Self {
        Self { pool }
    }
    fn err(context: &str, error: impl std::fmt::Display) -> AppError {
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
    fn parse_status(v: &str) -> Result<RuntimeServingNodeStatus, AppError> {
        match v {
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
    fn decode(row: &sqlx::mysql::MySqlRow) -> Result<RuntimeServingNodeRecord, AppError> {
        let identity = RuntimeServingNodeIdentity {
            authority_key: row
                .try_get("authority_key")
                .map_err(|e| Self::err("decode node authority", e))?,
            node_id: row
                .try_get("node_id")
                .map_err(|e| Self::err("decode node id", e))?,
            node_incarnation_id: row
                .try_get("node_incarnation_id")
                .map_err(|e| Self::err("decode node incarnation", e))?,
            activation_id: row
                .try_get("activation_id")
                .map_err(|e| Self::err("decode node activation", e))?,
            authority_event_sequence: Self::from_i64(
                row.try_get("authority_event_sequence")
                    .map_err(|e| Self::err("decode authority sequence", e))?,
                "authority sequence",
            )?,
            fencing_epoch: Self::from_i64(
                row.try_get("fencing_epoch")
                    .map_err(|e| Self::err("decode fencing epoch", e))?,
                "fencing epoch",
            )?,
            generation: eghil_contracts::RuntimeGenerationRef {
                generation: Self::from_i64(
                    row.try_get("generation")
                        .map_err(|e| Self::err("decode generation", e))?,
                    "generation",
                )?,
                sha256: row
                    .try_get("manifest_sha256")
                    .map_err(|e| Self::err("decode manifest digest", e))?,
            },
        };
        identity.validate()?;
        Ok(RuntimeServingNodeRecord {
            identity,
            status: Self::parse_status(
                &row.try_get::<String, _>("status")
                    .map_err(|e| Self::err("decode node status", e))?,
            )?,
            state_sequence: Self::from_i64(
                row.try_get("state_sequence")
                    .map_err(|e| Self::err("decode state sequence", e))?,
                "state sequence",
            )?,
            runtime_snapshot_sha256: row
                .try_get("runtime_snapshot_sha256")
                .map_err(|e| Self::err("decode snapshot digest", e))?,
            executable_bundle_sha256: row
                .try_get("executable_bundle_sha256")
                .map_err(|e| Self::err("decode bundle digest", e))?,
            verification_report_sha256: row
                .try_get("verification_report_sha256")
                .map_err(|e| Self::err("decode verification digest", e))?,
            readiness_report_sha256: row
                .try_get("readiness_report_sha256")
                .map_err(|e| Self::err("decode readiness digest", e))?,
            failure_code: row
                .try_get("failure_code")
                .map_err(|e| Self::err("decode failure code", e))?,
        })
    }
    const SELECT_NODE: &'static str = "SELECT authority_key,node_id,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,status,state_sequence,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code FROM eghil_runtime_serving_nodes";

    async fn validate_head(
        tx: &mut Transaction<'_, MySql>,
        i: &RuntimeServingNodeIdentity,
        superseded: bool,
    ) -> Result<(), AppError> {
        let row = sqlx::query("SELECT event_sequence,fencing_epoch,active_generation,active_sha256,active_activation_id,pending_activation_id FROM eghil_runtime_activation_heads WHERE authority_key=? FOR SHARE")
            .bind(&i.authority_key).fetch_optional(&mut **tx).await.map_err(|e| Self::err("lock KF17 head for node transition", e))?
            .ok_or_else(|| AppError::conflict("serving node authority head does not exist"))?;
        let seq: i64 = row
            .try_get("event_sequence")
            .map_err(|e| Self::err("decode KF17 sequence", e))?;
        let fence: i64 = row
            .try_get("fencing_epoch")
            .map_err(|e| Self::err("decode KF17 fence", e))?;
        let generation: Option<i64> = row
            .try_get("active_generation")
            .map_err(|e| Self::err("decode active generation", e))?;
        let digest: Option<String> = row
            .try_get("active_sha256")
            .map_err(|e| Self::err("decode active digest", e))?;
        let activation: Option<Uuid> = row
            .try_get("active_activation_id")
            .map_err(|e| Self::err("decode active id", e))?;
        let pending: Option<Uuid> = row
            .try_get("pending_activation_id")
            .map_err(|e| Self::err("decode pending id", e))?;
        let matches = seq >= Self::to_i64(i.authority_event_sequence, "authority sequence")?
            && fence >= Self::to_i64(i.fencing_epoch, "fence")?
            && generation == Some(Self::to_i64(i.generation.generation, "generation")?)
            && digest.as_deref() == Some(i.generation.sha256.as_str())
            && activation == Some(i.activation_id)
            && pending.is_none();
        if superseded {
            let active_activation_is_different =
                activation.is_some_and(|active| active != i.activation_id);
            let committed_replacement = pending.is_none()
                && active_activation_is_different
                && seq > Self::to_i64(i.authority_event_sequence, "authority sequence")?
                && fence > Self::to_i64(i.fencing_epoch, "fencing epoch")?;
            if !committed_replacement {
                return Err(AppError::conflict(
                    "a node may be superseded only after a different KF17 activation is committed",
                ));
            }
        } else if !matches {
            return Err(AppError::conflict(
                "serving node transition is stale or a new activation is pending",
            ));
        }
        Ok(())
    }
    async fn locked_current(
        tx: &mut Transaction<'_, MySql>,
        authority: &str,
        node: &str,
    ) -> Result<Option<RuntimeServingNodeRecord>, AppError> {
        let query = format!(
            "{} WHERE authority_key=? AND node_id=? FOR UPDATE",
            Self::SELECT_NODE
        );
        let row = sqlx::query(&query)
            .bind(authority)
            .bind(node)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|e| Self::err("lock serving node projection", e))?;
        let record = row.as_ref().map(Self::decode).transpose()?;
        if let Some(record) = &record {
            let (count, first, last): (u64, Option<i64>, Option<i64>) = sqlx::query_as("SELECT COUNT(*),MIN(state_sequence),MAX(state_sequence) FROM eghil_runtime_serving_node_events WHERE authority_key=? AND node_id=?")
                .bind(authority).bind(node).fetch_one(&mut **tx).await.map_err(|e| Self::err("validate node event continuity", e))?;
            if count != record.state_sequence
                || first != Some(1)
                || last != Some(Self::to_i64(record.state_sequence, "state sequence")?)
            {
                return Err(AppError::persistence(
                    "serving node event history is incomplete or discontinuous",
                ));
            }
            let latest: Option<ServingNodeEventRow> = sqlx::query_as(
                "SELECT status,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code FROM eghil_runtime_serving_node_events WHERE authority_key=? AND node_id=? AND state_sequence=?"
            ).bind(authority).bind(node).bind(Self::to_i64(record.state_sequence,"state sequence")?)
                .fetch_optional(&mut **tx).await.map_err(|e| Self::err("read latest node event", e))?;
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
                || fence != Self::to_i64(record.identity.fencing_epoch, "fence")?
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
    async fn write_projection(
        tx: &mut Transaction<'_, MySql>,
        t: &RuntimeServingNodeTransition,
        seq: u64,
        insert: bool,
    ) -> Result<(), AppError> {
        let i = &t.identity;
        let sql = if insert {
            "INSERT INTO eghil_runtime_serving_nodes (authority_key,node_id,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,status,state_sequence,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,UTC_TIMESTAMP(6))"
        } else {
            "UPDATE eghil_runtime_serving_nodes SET node_incarnation_id=?,activation_id=?,authority_event_sequence=?,fencing_epoch=?,generation=?,manifest_sha256=?,status=?,state_sequence=?,runtime_snapshot_sha256=?,executable_bundle_sha256=?,verification_report_sha256=?,readiness_report_sha256=?,failure_code=?,updated_at=UTC_TIMESTAMP(6) WHERE authority_key=? AND node_id=?"
        };
        let result = if insert {
            sqlx::query(sql)
                .bind(&i.authority_key)
                .bind(&i.node_id)
                .bind(i.node_incarnation_id)
                .bind(i.activation_id)
                .bind(Self::to_i64(
                    i.authority_event_sequence,
                    "authority sequence",
                )?)
                .bind(Self::to_i64(i.fencing_epoch, "fencing epoch")?)
                .bind(Self::to_i64(i.generation.generation, "generation")?)
                .bind(&i.generation.sha256)
                .bind(t.next_status.as_str())
                .bind(Self::to_i64(seq, "state sequence")?)
                .bind(&t.runtime_snapshot_sha256)
                .bind(&t.executable_bundle_sha256)
                .bind(&t.verification_report_sha256)
                .bind(&t.readiness_report_sha256)
                .bind(&t.failure_code)
                .execute(&mut **tx)
                .await
                .map_err(|e| Self::err("insert serving node projection", e))?
        } else {
            sqlx::query(sql)
                .bind(i.node_incarnation_id)
                .bind(i.activation_id)
                .bind(Self::to_i64(
                    i.authority_event_sequence,
                    "authority sequence",
                )?)
                .bind(Self::to_i64(i.fencing_epoch, "fencing epoch")?)
                .bind(Self::to_i64(i.generation.generation, "generation")?)
                .bind(&i.generation.sha256)
                .bind(t.next_status.as_str())
                .bind(Self::to_i64(seq, "state sequence")?)
                .bind(&t.runtime_snapshot_sha256)
                .bind(&t.executable_bundle_sha256)
                .bind(&t.verification_report_sha256)
                .bind(&t.readiness_report_sha256)
                .bind(&t.failure_code)
                .bind(&i.authority_key)
                .bind(&i.node_id)
                .execute(&mut **tx)
                .await
                .map_err(|e| Self::err("update serving node projection", e))?
        };
        if result.rows_affected() != 1 {
            return Err(AppError::conflict(
                "serving node projection compare-and-swap lost",
            ));
        }
        Ok(())
    }
    async fn append_event(
        tx: &mut Transaction<'_, MySql>,
        t: &RuntimeServingNodeTransition,
        seq: u64,
        payload_sha256: &str,
    ) -> Result<(), AppError> {
        let i = &t.identity;
        sqlx::query("INSERT INTO eghil_runtime_serving_node_events (authority_key,node_id,state_sequence,operation_id,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,status,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code,request_payload_sha256) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")
            .bind(&i.authority_key).bind(&i.node_id).bind(Self::to_i64(seq,"state sequence")?).bind(t.operation_id)
            .bind(i.node_incarnation_id).bind(i.activation_id).bind(Self::to_i64(i.authority_event_sequence,"authority sequence")?)
            .bind(Self::to_i64(i.fencing_epoch,"fencing epoch")?).bind(Self::to_i64(i.generation.generation,"generation")?)
            .bind(&i.generation.sha256).bind(t.next_status.as_str()).bind(&t.runtime_snapshot_sha256)
            .bind(&t.executable_bundle_sha256).bind(&t.verification_report_sha256).bind(&t.readiness_report_sha256).bind(&t.failure_code).bind(payload_sha256)
            .execute(&mut **tx).await.map_err(|e| Self::err("append serving node event", e))?;
        Ok(())
    }
}

impl RuntimeServingNodeLedger for MySqlRuntimeServingNodeLedger {
    fn read<'a>(
        &'a self,
        authority_key: &'a str,
        node_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeServingNodeRecord>, AppError>> {
        Box::pin(async move {
            eghil_contracts::validate_authority_key(authority_key)?;
            if node_id.is_empty()
                || node_id.len() > 128
                || !node_id.is_ascii()
                || node_id.bytes().any(|b| b.is_ascii_control() || b == b' ')
            {
                return Err(AppError::validation("invalid serving node id"));
            }
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin MySQL serving node read", e))?;
            let query = format!(
                "{} WHERE authority_key=? AND node_id=? FOR SHARE",
                Self::SELECT_NODE
            );
            let row = sqlx::query(&query)
                .bind(authority_key)
                .bind(node_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| Self::err("read serving node projection", e))?;
            let record = row.as_ref().map(Self::decode).transpose()?;
            if let Some(record) = &record {
                let (count, first, last): (u64, Option<i64>, Option<i64>) = sqlx::query_as("SELECT COUNT(*),MIN(state_sequence),MAX(state_sequence) FROM eghil_runtime_serving_node_events WHERE authority_key=? AND node_id=?")
                    .bind(authority_key).bind(node_id).fetch_one(&mut *tx).await.map_err(|e| Self::err("validate serving node event history", e))?;
                if count != record.state_sequence
                    || first != Some(1)
                    || last != Some(Self::to_i64(record.state_sequence, "state sequence")?)
                {
                    return Err(AppError::persistence(
                        "serving node event history is incomplete or discontinuous",
                    ));
                }
                let latest: Option<ServingNodeEventRow> = sqlx::query_as(
                    "SELECT status,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code FROM eghil_runtime_serving_node_events WHERE authority_key=? AND node_id=? AND state_sequence=?"
                ).bind(authority_key).bind(node_id).bind(Self::to_i64(record.state_sequence,"state sequence")?)
                    .fetch_optional(&mut *tx).await.map_err(|e| Self::err("read latest node event", e))?;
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
                    || fence != Self::to_i64(record.identity.fencing_epoch, "fence")?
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
                .map_err(|e| Self::err("commit MySQL serving node read", e))?;
            Ok(record)
        })
    }
    fn transition<'a>(
        &'a self,
        t: RuntimeServingNodeTransition,
    ) -> BoxFuture<'a, Result<RuntimeServingNodeRecord, AppError>> {
        Box::pin(async move {
            t.validate()?;
            let payload_sha256 = Self::payload_sha256(&t)?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin MySQL serving node transition", e))?;
            let prior: Option<(i64,String,Uuid,String)> = sqlx::query_as("SELECT state_sequence,status,node_incarnation_id,request_payload_sha256 FROM eghil_runtime_serving_node_events WHERE authority_key=? AND node_id=? AND operation_id=?")
                .bind(&t.identity.authority_key).bind(&t.identity.node_id).bind(t.operation_id).fetch_optional(&mut *tx).await.map_err(|e| Self::err("resolve serving node operation id", e))?;
            if let Some((seq, status, incarnation, stored_payload_sha256)) = prior {
                if status != t.next_status.as_str()
                    || incarnation != t.identity.node_incarnation_id
                    || stored_payload_sha256 != payload_sha256
                {
                    return Err(AppError::conflict(
                        "serving node operation id reused with different payload",
                    ));
                }
                let query = format!("{} WHERE authority_key=? AND node_id=?", Self::SELECT_NODE);
                let row = sqlx::query(&query)
                    .bind(&t.identity.authority_key)
                    .bind(&t.identity.node_id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|e| Self::err("read idempotent node result", e))?;
                let record = Self::decode(&row)?;
                let prior_sequence = Self::from_i64(seq, "idempotent sequence")?;
                if record.state_sequence < prior_sequence {
                    return Err(AppError::persistence(
                        "serving node projection is behind its event",
                    ));
                }
                if record.state_sequence != prior_sequence {
                    return Err(AppError::conflict("serving node operation already committed and was superseded by a later state; read the current projection"));
                }
                tx.commit()
                    .await
                    .map_err(|e| Self::err("commit idempotent MySQL node transition", e))?;
                return Ok(record);
            }
            Self::validate_head(
                &mut tx,
                &t.identity,
                t.next_status == RuntimeServingNodeStatus::Superseded,
            )
            .await?;
            let current =
                Self::locked_current(&mut tx, &t.identity.authority_key, &t.identity.node_id)
                    .await?;
            let changed = current.as_ref().is_some_and(|r| r.identity != t.identity);
            if changed {
                if t.next_status != RuntimeServingNodeStatus::Observed
                    || t.expected_state_sequence != current.as_ref().map(|r| r.state_sequence)
                {
                    return Err(AppError::conflict(
                        "new node incarnation must begin with observed and CAS the prior state",
                    ));
                }
                let live: Option<bool> = sqlx::query_scalar("SELECT lease_expires_at > UTC_TIMESTAMP(6) FROM eghil_runtime_serving_admission_leases WHERE authority_key=? AND node_id=?")
                    .bind(&t.identity.authority_key).bind(&t.identity.node_id).fetch_optional(&mut *tx).await.map_err(|e| Self::err("check prior admission lease", e))?;
                if live == Some(true) {
                    return Err(AppError::conflict(
                        "prior node incarnation still owns a live admission lease",
                    ));
                }
            } else {
                validate_node_transition(current.as_ref(), &t)?;
            }
            let mut persisted = t.clone();
            if !changed {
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
            }
            persisted.validate()?;
            let sequence = current
                .as_ref()
                .map(|r| {
                    r.state_sequence.checked_add(1).ok_or_else(|| {
                        AppError::persistence("serving node state sequence exhausted")
                    })
                })
                .transpose()?
                .unwrap_or(1);
            Self::write_projection(&mut tx, &persisted, sequence, current.is_none()).await?;
            Self::append_event(&mut tx, &persisted, sequence, &payload_sha256).await?;
            let query = format!("{} WHERE authority_key=? AND node_id=?", Self::SELECT_NODE);
            let row = sqlx::query(&query)
                .bind(&t.identity.authority_key)
                .bind(&t.identity.node_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| Self::err("read committed node projection", e))?;
            let record = Self::decode(&row)?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit MySQL serving node transition", e))?;
            Ok(record)
        })
    }
}

