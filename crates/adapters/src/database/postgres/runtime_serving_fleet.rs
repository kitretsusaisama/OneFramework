//! PostgreSQL KF19 authoritative serving-fleet membership and legacy retirement.

use eghil_contracts::{
    fleet_inventory_sha256, validate_fleet_transition, RuntimeFleetMemberRecord,
    RuntimeFleetMemberStatus, RuntimeFleetMembershipTransition, RuntimeServingFleetAuthority,
    RuntimeServingFleetStatus, KF19_SERVING_PROTOCOL_VERSION,
};
use eghil_foundation::{futures::BoxFuture, AppError};
use kernel::digest::ContentDigest;
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

// The wide `sqlx::query_as` row tuples are named here: they are longer than the
// queries they describe, and clippy refuses to let them appear inline.
type FleetMemberLatestRow = (String, Option<Uuid>, i32, Option<String>, Option<String>);

#[derive(Clone)]
pub struct PgRuntimeServingFleetAuthority {
    pool: PgPool,
}

impl PgRuntimeServingFleetAuthority {
    pub fn new(pool: PgPool) -> Self {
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
    fn protocol_i32(value: u32) -> Result<i32, AppError> {
        i32::try_from(value).map_err(|_| {
            AppError::validation("KF19 protocol version exceeds database INTEGER range")
        })
    }
    fn parse_status(value: &str) -> Result<RuntimeFleetMemberStatus, AppError> {
        match value {
            "expected" => Ok(RuntimeFleetMemberStatus::Expected),
            "enrolled" => Ok(RuntimeFleetMemberStatus::Enrolled),
            "serving" => Ok(RuntimeFleetMemberStatus::Serving),
            "draining" => Ok(RuntimeFleetMemberStatus::Draining),
            "drained" => Ok(RuntimeFleetMemberStatus::Drained),
            "retired" => Ok(RuntimeFleetMemberStatus::Retired),
            "quarantined" => Ok(RuntimeFleetMemberStatus::Quarantined),
            _ => Err(AppError::persistence(
                "database contains an unknown KF19 fleet status",
            )),
        }
    }
    fn decode(row: &sqlx::postgres::PgRow) -> Result<RuntimeFleetMemberRecord, AppError> {
        let record = RuntimeFleetMemberRecord {
            authority_key: row
                .try_get("authority_key")
                .map_err(|e| Self::err("decode KF19 authority", e))?,
            node_id: row
                .try_get("node_id")
                .map_err(|e| Self::err("decode KF19 node", e))?,
            status: Self::parse_status(
                &row.try_get::<String, _>("status")
                    .map_err(|e| Self::err("decode KF19 status", e))?,
            )?,
            membership_epoch: Self::from_i64(
                row.try_get("membership_epoch")
                    .map_err(|e| Self::err("decode KF19 membership epoch", e))?,
                "membership epoch",
            )?,
            node_incarnation_id: row
                .try_get("node_incarnation_id")
                .map_err(|e| Self::err("decode KF19 incarnation", e))?,
            protocol_version: u32::try_from(
                row.try_get::<i32, _>("protocol_version")
                    .map_err(|e| Self::err("decode KF19 protocol version", e))?,
            )
            .map_err(|_| {
                AppError::persistence("database contains a negative KF19 protocol version")
            })?,
            capabilities_sha256: row
                .try_get("capabilities_sha256")
                .map_err(|e| Self::err("decode KF19 capabilities digest", e))?,
            failure_code: row
                .try_get("failure_code")
                .map_err(|e| Self::err("decode KF19 failure code", e))?,
        };
        if record.membership_epoch == 0 {
            return Err(AppError::persistence(
                "KF19 member projection has zero membership epoch",
            ));
        }
        Ok(record)
    }
    const SELECT_MEMBER: &'static str = "SELECT authority_key,node_id,status,membership_epoch,node_incarnation_id,protocol_version,capabilities_sha256,failure_code FROM eghil_runtime_fleet_members";
    async fn verify_member_event_tx(
        tx: &mut Transaction<'_, Postgres>,
        authority: &str,
        node: &str,
        current: &RuntimeFleetMemberRecord,
    ) -> Result<(), AppError> {
        let (count, first, last): (i64, Option<i64>, Option<i64>) = sqlx::query_as(
            "SELECT COUNT(*),MIN(node_membership_epoch),MAX(node_membership_epoch) FROM eghil_runtime_fleet_member_events WHERE authority_key=$1 AND node_id=$2"
        ).bind(authority).bind(node).fetch_one(&mut **tx).await.map_err(|e| Self::err("verify KF19 member event continuity", e))?;
        if Self::from_i64(count, "member event count")? != current.membership_epoch
            || first != Some(1)
            || last != Some(Self::to_i64(current.membership_epoch, "member epoch")?)
        {
            return Err(AppError::persistence(
                "KF19 member event history is incomplete or discontinuous",
            ));
        }
        let latest: Option<FleetMemberLatestRow> = sqlx::query_as(
            "SELECT status,node_incarnation_id,protocol_version,capabilities_sha256,failure_code FROM eghil_runtime_fleet_member_events WHERE authority_key=$1 AND node_id=$2 AND node_membership_epoch=$3"
        ).bind(authority).bind(node).bind(Self::to_i64(current.membership_epoch,"member epoch")?)
            .fetch_optional(&mut **tx).await.map_err(|e| Self::err("read latest immutable KF19 member event",e))?;
        let Some((status, incarnation, protocol, capabilities, failure)) = latest else {
            return Err(AppError::persistence(
                "KF19 member projection has no matching immutable event",
            ));
        };
        if status != current.status.as_str()
            || incarnation != current.node_incarnation_id
            || u32::try_from(protocol).ok() != Some(current.protocol_version)
            || capabilities != current.capabilities_sha256
            || failure != current.failure_code
        {
            return Err(AppError::persistence(
                "KF19 member projection does not match its latest immutable event",
            ));
        }
        Ok(())
    }
    async fn read_member_tx(
        tx: &mut Transaction<'_, Postgres>,
        authority: &str,
        node: &str,
    ) -> Result<Option<RuntimeFleetMemberRecord>, AppError> {
        let row = sqlx::query(&format!(
            "{} WHERE authority_key=$1 AND node_id=$2 FOR UPDATE",
            Self::SELECT_MEMBER
        ))
        .bind(authority)
        .bind(node)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| Self::err("lock KF19 member projection", e))?;
        let record = row.as_ref().map(Self::decode).transpose()?;
        if let Some(current) = &record {
            Self::verify_member_event_tx(tx, authority, node, current).await?;
        }
        Ok(record)
    }
    async fn read_members_tx(
        tx: &mut Transaction<'_, Postgres>,
        authority: &str,
    ) -> Result<Vec<RuntimeFleetMemberRecord>, AppError> {
        let rows = sqlx::query(&format!(
            "{} WHERE authority_key=$1 ORDER BY node_id",
            Self::SELECT_MEMBER
        ))
        .bind(authority)
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| Self::err("read KF19 fleet inventory", e))?;
        let mut records = Vec::with_capacity(rows.len());
        for row in &rows {
            let record = Self::decode(row)?;
            Self::verify_member_event_tx(tx, authority, &record.node_id, &record).await?;
            records.push(record);
        }
        Ok(records)
    }
    async fn verify_platform_role(tx: &mut Transaction<'_, Postgres>) -> Result<(), AppError> {
        let role: String = sqlx::query_scalar("SELECT current_user")
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| Self::err("verify KF19 platform role", e))?;
        if role != "eghil_platform" {
            return Err(AppError::denied(
                "KF19 fleet authority requires eghil_platform database role",
            ));
        }
        Ok(())
    }
    async fn ensure_transition_safety(
        tx: &mut Transaction<'_, Postgres>,
        t: &RuntimeFleetMembershipTransition,
    ) -> Result<(), AppError> {
        match t.next_status {
            RuntimeFleetMemberStatus::Serving => {
                let incarnation = t
                    .node_incarnation_id
                    .ok_or_else(|| AppError::validation("serving member requires incarnation"))?;
                let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM eghil_runtime_serving_nodes n JOIN eghil_runtime_serving_admission_leases l ON l.authority_key=n.authority_key AND l.node_id=n.node_id AND l.node_incarnation_id=n.node_incarnation_id AND l.activation_id=n.activation_id WHERE n.authority_key=$1 AND n.node_id=$2 AND n.node_incarnation_id=$3 AND n.status='serving' AND l.lease_expires_at>clock_timestamp())")
                    .bind(&t.authority_key).bind(&t.node_id).bind(incarnation).fetch_one(&mut **tx).await.map_err(|e| Self::err("verify KF18 readiness and live admission before KF19 serving state",e))?;
                if !exists {
                    return Err(AppError::conflict("KF19 member cannot become serving without exact KF18 serving evidence and a live admission lease"));
                }
            }
            RuntimeFleetMemberStatus::Drained | RuntimeFleetMemberStatus::Retired => {
                let live: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM eghil_runtime_serving_admission_leases WHERE authority_key=$1 AND node_id=$2 AND lease_expires_at>clock_timestamp())")
                    .bind(&t.authority_key).bind(&t.node_id).fetch_one(&mut **tx).await.map_err(|e| Self::err("verify KF19 drain has no live admission lease",e))?;
                if live {
                    return Err(AppError::conflict("KF19 member cannot be drained or retired while its serving admission lease is live"));
                }
            }
            RuntimeFleetMemberStatus::Quarantined => {
                // Do not shorten an already-issued DB lease. Admission checks
                // reject all future acquire/renew calls from this state. Keeping
                // the original expiry preserves the proof that the conservative
                // KF18 local deadline (which precedes DB expiry) has elapsed
                // before Quarantined -> Retired or a subsequent cutover.
            }
            _ => {}
        }
        Ok(())
    }
    async fn read_status_tx(
        tx: &mut Transaction<'_, Postgres>,
        authority: &str,
    ) -> Result<Option<RuntimeServingFleetStatus>, AppError> {
        let head: Option<(i64,bool,Option<String>,bool)> = sqlx::query_as("SELECT membership_epoch,legacy_bridge_sealed,inventory_sha256,inventory_complete FROM eghil_runtime_fleet_heads WHERE authority_key=$1 FOR SHARE")
            .bind(authority).fetch_optional(&mut **tx).await.map_err(|e| Self::err("read KF19 fleet head",e))?;
        let Some((epoch, sealed, inventory, stored_complete)) = head else {
            return Ok(None);
        };
        // Every increment of the fleet head must have exactly one immutable
        // event, either a member transition or a seal/re-attestation event.
        // This detects silent head-epoch edits and cross-table event gaps.
        let (event_count,distinct_count,first_epoch,last_epoch):(i64,i64,Option<i64>,Option<i64>) = sqlx::query_as(
            "SELECT COUNT(*),COUNT(DISTINCT fleet_epoch),MIN(fleet_epoch),MAX(fleet_epoch) FROM (SELECT fleet_epoch FROM eghil_runtime_fleet_member_events WHERE authority_key=$1 UNION ALL SELECT fleet_epoch FROM eghil_runtime_fleet_head_events WHERE authority_key=$1) AS kf19_events"
        ).bind(authority).fetch_one(&mut **tx).await.map_err(|e|Self::err("verify KF19 fleet event continuity",e))?;
        let expected_events = epoch
            .checked_sub(1)
            .ok_or_else(|| AppError::persistence("KF19 fleet epoch is below its initial value"))?;
        if event_count != expected_events
            || distinct_count != event_count
            || (event_count == 0 && (first_epoch.is_some() || last_epoch.is_some()))
            || (event_count > 0 && (first_epoch != Some(2) || last_epoch != Some(epoch)))
        {
            return Err(AppError::persistence(
                "KF19 fleet head epoch does not match a contiguous immutable fleet-event history",
            ));
        }
        let members = Self::read_members_tx(tx, authority).await?;
        if sealed {
            let latest: Option<(String,String)> = sqlx::query_as("SELECT event_kind,inventory_sha256 FROM eghil_runtime_fleet_head_events WHERE authority_key=$1 ORDER BY fleet_epoch DESC LIMIT 1")
                .bind(authority).fetch_optional(&mut **tx).await.map_err(|e| Self::err("verify KF19 head seal event",e))?;
            let Some((kind, event_digest)) = latest else {
                return Err(AppError::persistence(
                    "KF19 sealed fleet has no immutable head event",
                ));
            };
            if !matches!(kind.as_str(), "legacy_bridge_sealed" | "inventory_attested")
                || inventory.as_deref() != Some(event_digest.as_str())
            {
                return Err(AppError::persistence(
                    "KF19 sealed fleet head does not match its latest immutable inventory event",
                ));
            }
        }
        let digest = fleet_inventory_sha256(&members)?;
        let inventory_complete = stored_complete && inventory.as_deref() == Some(digest.as_str());
        let member_count = members.len() as u64;
        let serving_count = members
            .iter()
            .filter(|m| m.status == RuntimeFleetMemberStatus::Serving)
            .count() as u64;
        let retired_count = members
            .iter()
            .filter(|m| m.status == RuntimeFleetMemberStatus::Retired)
            .count() as u64;
        let blocked_count = member_count
            .saturating_sub(serving_count)
            .saturating_sub(retired_count);
        let status = RuntimeServingFleetStatus {
            authority_key: authority.to_string(),
            membership_epoch: Self::from_i64(epoch, "fleet epoch")?,
            member_count,
            serving_count,
            retired_count,
            blocked_count,
            inventory_sha256: digest,
            inventory_complete,
            legacy_bridge_sealed: sealed,
        };
        status.validate()?;
        Ok(Some(status))
    }
}

impl RuntimeServingFleetAuthority for PgRuntimeServingFleetAuthority {
    fn read_member<'a>(
        &'a self,
        authority_key: &'a str,
        node_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeFleetMemberRecord>, AppError>> {
        Box::pin(async move {
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF19 member read", e))?;
            let result = Self::read_member_tx(&mut tx, authority_key, node_id).await?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF19 member read", e))?;
            Ok(result)
        })
    }

    fn transition<'a>(
        &'a self,
        t: RuntimeFleetMembershipTransition,
    ) -> BoxFuture<'a, Result<RuntimeFleetMemberRecord, AppError>> {
        Box::pin(async move {
            t.validate()?;
            let payload = ContentDigest::of_bytes(
                &serde_json::to_vec(&t)
                    .map_err(|e| Self::err("serialize KF19 idempotency payload", e))?,
            )
            .to_hex();
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF19 member transition", e))?;
            Self::verify_platform_role(&mut tx).await?;
            sqlx::query("INSERT INTO eghil_runtime_fleet_heads(authority_key) VALUES($1) ON CONFLICT(authority_key) DO NOTHING")
                .bind(&t.authority_key).execute(&mut *tx).await.map_err(|e| Self::err("ensure KF19 fleet head",e))?;
            let _: i64 = sqlx::query_scalar("SELECT membership_epoch FROM eghil_runtime_fleet_heads WHERE authority_key=$1 FOR UPDATE")
                .bind(&t.authority_key).fetch_one(&mut *tx).await.map_err(|e| Self::err("lock KF19 fleet head",e))?;
            let duplicate: Option<String> = sqlx::query_scalar("SELECT request_payload_sha256 FROM eghil_runtime_fleet_member_events WHERE authority_key=$1 AND operation_id=$2")
                .bind(&t.authority_key).bind(t.operation_id).fetch_optional(&mut *tx).await.map_err(|e| Self::err("check KF19 operation idempotency",e))?;
            if let Some(previous) = duplicate {
                if previous != payload {
                    return Err(AppError::conflict(
                        "KF19 operation id was reused with a different payload",
                    ));
                }
                let record = Self::read_member_tx(&mut tx, &t.authority_key, &t.node_id)
                    .await?
                    .ok_or_else(|| {
                        AppError::persistence("KF19 idempotent operation has no member projection")
                    })?;
                tx.commit()
                    .await
                    .map_err(|e| Self::err("commit KF19 idempotent read", e))?;
                return Ok(record);
            }
            let current = Self::read_member_tx(&mut tx, &t.authority_key, &t.node_id).await?;
            validate_fleet_transition(current.as_ref(), &t)?;
            Self::ensure_transition_safety(&mut tx, &t).await?;
            let node_epoch = current.as_ref().map_or(Ok(1), |r| {
                r.membership_epoch
                    .checked_add(1)
                    .ok_or_else(|| AppError::persistence("KF19 node membership epoch exhausted"))
            })?;
            let node_epoch_i64 = Self::to_i64(node_epoch, "node membership epoch")?;
            let incarnation = t.node_incarnation_id;
            if current.is_some() {
                sqlx::query("UPDATE eghil_runtime_fleet_members SET status=$3,membership_epoch=$4,node_incarnation_id=$5,protocol_version=$6,capabilities_sha256=$7,failure_code=$8,updated_at=clock_timestamp() WHERE authority_key=$1 AND node_id=$2")
                    .bind(&t.authority_key).bind(&t.node_id).bind(t.next_status.as_str()).bind(node_epoch_i64).bind(incarnation)
                    .bind(Self::protocol_i32(t.protocol_version)?).bind(&t.capabilities_sha256).bind(&t.failure_code).execute(&mut *tx).await.map_err(|e| Self::err("update KF19 member projection",e))?;
            } else {
                sqlx::query("INSERT INTO eghil_runtime_fleet_members(authority_key,node_id,status,membership_epoch,node_incarnation_id,protocol_version,capabilities_sha256,failure_code,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,clock_timestamp())")
                    .bind(&t.authority_key).bind(&t.node_id).bind(t.next_status.as_str()).bind(node_epoch_i64).bind(incarnation)
                    .bind(Self::protocol_i32(t.protocol_version)?).bind(&t.capabilities_sha256).bind(&t.failure_code).execute(&mut *tx).await.map_err(|e| Self::err("insert KF19 member projection",e))?;
            }
            sqlx::query("UPDATE eghil_runtime_fleet_heads SET membership_epoch=membership_epoch+1,updated_at=clock_timestamp() WHERE authority_key=$1")
                .bind(&t.authority_key).execute(&mut *tx).await.map_err(|e| Self::err("advance KF19 fleet epoch",e))?;
            let fleet_epoch: i64 = sqlx::query_scalar(
                "SELECT membership_epoch FROM eghil_runtime_fleet_heads WHERE authority_key=$1",
            )
            .bind(&t.authority_key)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| Self::err("read updated KF19 fleet epoch", e))?;
            sqlx::query("INSERT INTO eghil_runtime_fleet_member_events(authority_key,node_id,node_membership_epoch,fleet_epoch,operation_id,status,node_incarnation_id,protocol_version,capabilities_sha256,failure_code,request_payload_sha256) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)")
                .bind(&t.authority_key).bind(&t.node_id).bind(node_epoch_i64).bind(fleet_epoch).bind(t.operation_id).bind(t.next_status.as_str())
                .bind(incarnation).bind(Self::protocol_i32(t.protocol_version)?).bind(&t.capabilities_sha256).bind(&t.failure_code).bind(payload)
                .execute(&mut *tx).await.map_err(|e| Self::err("append immutable KF19 member event",e))?;
            let row = sqlx::query(&format!(
                "{} WHERE authority_key=$1 AND node_id=$2",
                Self::SELECT_MEMBER
            ))
            .bind(&t.authority_key)
            .bind(&t.node_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| Self::err("read updated KF19 member", e))?;
            let record = Self::decode(&row)?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF19 member transition", e))?;
            Ok(record)
        })
    }

    fn read_status<'a>(
        &'a self,
        authority_key: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeServingFleetStatus>, AppError>> {
        Box::pin(async move {
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF19 fleet status read", e))?;
            let status = Self::read_status_tx(&mut tx, authority_key).await?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF19 fleet status read", e))?;
            Ok(status)
        })
    }

    fn seal_legacy_bridge<'a>(
        &'a self,
        authority_key: &'a str,
        expected_membership_epoch: u64,
        expected_inventory_sha256: &'a str,
    ) -> BoxFuture<'a, Result<RuntimeServingFleetStatus, AppError>> {
        Box::pin(async move {
            if expected_inventory_sha256.len() != 64
                || !expected_inventory_sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(AppError::validation(
                    "KF19 inventory digest must be lowercase SHA-256",
                ));
            }
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF19 legacy retirement seal", e))?;
            Self::verify_platform_role(&mut tx).await?;
            sqlx::query("INSERT INTO eghil_runtime_fleet_heads(authority_key) VALUES($1) ON CONFLICT(authority_key) DO NOTHING").bind(authority_key)
                .execute(&mut *tx).await.map_err(|e| Self::err("ensure KF19 fleet head before seal",e))?;
            let (epoch,sealed,stored_inventory,stored_complete): (i64,bool,Option<String>,bool) = sqlx::query_as("SELECT membership_epoch,legacy_bridge_sealed,inventory_sha256,inventory_complete FROM eghil_runtime_fleet_heads WHERE authority_key=$1 FOR UPDATE")
                .bind(authority_key).fetch_one(&mut *tx).await.map_err(|e| Self::err("lock KF19 fleet head for seal",e))?;
            let members = Self::read_members_tx(&mut tx, authority_key).await?;
            let actual_inventory = fleet_inventory_sha256(&members)?;
            if sealed
                && stored_complete
                && stored_inventory.as_deref() == Some(expected_inventory_sha256)
                && actual_inventory == expected_inventory_sha256
            {
                let status = Self::read_status_tx(&mut tx, authority_key)
                    .await?
                    .ok_or_else(|| AppError::persistence("sealed KF19 fleet head disappeared"))?;
                tx.commit()
                    .await
                    .map_err(|e| Self::err("commit idempotent KF19 seal read", e))?;
                return Ok(status);
            }
            if Self::from_i64(epoch, "fleet epoch")? != expected_membership_epoch {
                return Err(AppError::conflict(
                    "KF19 fleet changed since the inventory was reviewed",
                ));
            }
            if members.is_empty() || actual_inventory != expected_inventory_sha256 {
                return Err(AppError::conflict("KF19 fleet inventory digest does not match the current expected-node inventory"));
            }
            for member in &members {
                match member.status {
                    RuntimeFleetMemberStatus::Serving => {
                        let incarnation = member.node_incarnation_id.ok_or_else(|| AppError::persistence("serving member is missing incarnation"))?;
                        let healthy: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM eghil_runtime_serving_nodes n JOIN eghil_runtime_serving_admission_leases l ON l.authority_key=n.authority_key AND l.node_id=n.node_id AND l.node_incarnation_id=n.node_incarnation_id AND l.activation_id=n.activation_id WHERE n.authority_key=$1 AND n.node_id=$2 AND n.node_incarnation_id=$3 AND n.status='serving' AND l.lease_expires_at>clock_timestamp())")
                            .bind(authority_key).bind(&member.node_id).bind(incarnation).fetch_one(&mut *tx).await.map_err(|e| Self::err("verify live serving member before retirement seal",e))?;
                        if !healthy { return Err(AppError::conflict("KF19 seal requires every serving member to have exact durable KF18 serving evidence and a live admission lease")); }
                    }
                    RuntimeFleetMemberStatus::Retired => {
                        let live: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM eghil_runtime_serving_admission_leases WHERE authority_key=$1 AND node_id=$2 AND lease_expires_at>clock_timestamp())")
                            .bind(authority_key).bind(&member.node_id).fetch_one(&mut *tx).await.map_err(|e| Self::err("verify retired member has no live lease",e))?;
                        if live { return Err(AppError::conflict("KF19 retired member still has a live serving lease")); }
                    }
                    RuntimeFleetMemberStatus::Enrolled | RuntimeFleetMemberStatus::Drained if sealed => {},
                    _ => return Err(AppError::conflict("KF19 legacy bridge cannot be sealed while any expected node is not serving or retired; re-attestation after sealing permits enrolled or drained nodes")),
                }
            }
            sqlx::query("UPDATE eghil_runtime_fleet_heads SET membership_epoch=membership_epoch+1,inventory_sha256=$2,inventory_complete=TRUE,legacy_bridge_sealed=TRUE,sealed_at=COALESCE(sealed_at,clock_timestamp()),updated_at=clock_timestamp() WHERE authority_key=$1")
                .bind(authority_key).bind(expected_inventory_sha256).execute(&mut *tx).await.map_err(|e| Self::err("seal KF19 legacy bridge",e))?;
            let new_epoch: i64 = sqlx::query_scalar(
                "SELECT membership_epoch FROM eghil_runtime_fleet_heads WHERE authority_key=$1",
            )
            .bind(authority_key)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| Self::err("read sealed KF19 epoch", e))?;
            let event_kind = if sealed {
                "inventory_attested"
            } else {
                "legacy_bridge_sealed"
            };
            sqlx::query("INSERT INTO eghil_runtime_fleet_head_events(authority_key,fleet_epoch,event_kind,inventory_sha256,actor) VALUES($1,$2,$3,$4,current_user)")
                .bind(authority_key).bind(new_epoch).bind(event_kind).bind(expected_inventory_sha256).execute(&mut *tx).await.map_err(|e| Self::err("append KF19 legacy retirement event",e))?;
            let status = Self::read_status_tx(&mut tx, authority_key)
                .await?
                .ok_or_else(|| AppError::persistence("KF19 fleet head missing after seal"))?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF19 legacy retirement seal", e))?;
            Ok(status)
        })
    }

    fn assert_node_eligible<'a>(
        &'a self,
        authority_key: &'a str,
        node_id: &'a str,
        incarnation: Uuid,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF19 eligibility check", e))?;
            // Lock order is fleet head then member projection. This serializes
            // the preflight with membership transitions and validates both the
            // immutable event chain and the live roster digest.
            let status = Self::read_status_tx(&mut tx, authority_key)
                .await?
                .ok_or_else(|| AppError::denied("KF19 fleet head is not initialized"))?;
            if status.legacy_bridge_sealed && !status.inventory_complete {
                return Err(AppError::denied(
                    "KF19 sealed inventory is incomplete or has a stale roster digest",
                ));
            }
            let member = Self::read_member_tx(&mut tx, authority_key, node_id)
                .await?
                .ok_or_else(|| {
                    AppError::denied(
                        "serving node is not present in the authoritative KF19 fleet inventory",
                    )
                })?;
            if member.node_incarnation_id != Some(incarnation)
                || member.protocol_version < KF19_SERVING_PROTOCOL_VERSION
                || member.capabilities_sha256.is_none()
                || !matches!(
                    member.status,
                    RuntimeFleetMemberStatus::Enrolled | RuntimeFleetMemberStatus::Serving
                )
            {
                return Err(AppError::denied(
                    "serving node is not enrolled for this process incarnation and KF19 protocol",
                ));
            }
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF19 eligibility check", e))?;
            Ok(())
        })
    }
}

