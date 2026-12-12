//! MySQL/InnoDB KF19 authoritative serving-fleet membership and legacy retirement.

use eghil_contracts::{
    fleet_inventory_sha256, validate_fleet_transition, RuntimeFleetMemberRecord,
    RuntimeFleetMemberStatus, RuntimeFleetMembershipTransition, RuntimeServingFleetAuthority,
    RuntimeServingFleetStatus, KF19_SERVING_PROTOCOL_VERSION,
};
use eghil_foundation::{futures::BoxFuture, AppError};
use kernel::digest::ContentDigest;
use sqlx::{MySql, MySqlPool, Row, Transaction};
use uuid::Uuid;

// Wide `sqlx::query_as` row tuple, named because it is longer than the query
// that produces it and clippy refuses to let it appear inline.
type FleetMemberLatestRow = (String, Option<Uuid>, i32, Option<String>, Option<String>);

#[derive(Clone)]
pub struct MySqlRuntimeServingFleetAuthority {
    pool: MySqlPool,
}

impl MySqlRuntimeServingFleetAuthority {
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
    fn protocol_i32(value: u32) -> Result<i32, AppError> {
        i32::try_from(value).map_err(|_| {
            AppError::validation("KF19 protocol version exceeds database INTEGER range")
        })
    }
    fn parse_status(v: &str) -> Result<RuntimeFleetMemberStatus, AppError> {
        match v {
            "expected" => Ok(RuntimeFleetMemberStatus::Expected),
            "enrolled" => Ok(RuntimeFleetMemberStatus::Enrolled),
            "serving" => Ok(RuntimeFleetMemberStatus::Serving),
            "draining" => Ok(RuntimeFleetMemberStatus::Draining),
            "drained" => Ok(RuntimeFleetMemberStatus::Drained),
            "retired" => Ok(RuntimeFleetMemberStatus::Retired),
            "quarantined" => Ok(RuntimeFleetMemberStatus::Quarantined),
            _ => Err(AppError::persistence(
                "database contains unknown KF19 fleet status",
            )),
        }
    }
    fn decode(row: &sqlx::mysql::MySqlRow) -> Result<RuntimeFleetMemberRecord, AppError> {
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
                    .map_err(|e| Self::err("decode KF19 member epoch", e))?,
                "member epoch",
            )?,
            node_incarnation_id: row
                .try_get("node_incarnation_id")
                .map_err(|e| Self::err("decode KF19 incarnation", e))?,
            protocol_version: u32::try_from(
                row.try_get::<i32, _>("protocol_version")
                    .map_err(|e| Self::err("decode KF19 protocol", e))?,
            )
            .map_err(|_| {
                AppError::persistence("database contains a negative KF19 protocol version")
            })?,
            capabilities_sha256: row
                .try_get("capabilities_sha256")
                .map_err(|e| Self::err("decode KF19 capabilities", e))?,
            failure_code: row
                .try_get("failure_code")
                .map_err(|e| Self::err("decode KF19 failure", e))?,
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
        tx: &mut Transaction<'_, MySql>,
        authority: &str,
        node: &str,
        current: &RuntimeFleetMemberRecord,
    ) -> Result<(), AppError> {
        let (count,first,last):(u64,Option<i64>,Option<i64>)=sqlx::query_as("SELECT COUNT(*),MIN(node_membership_epoch),MAX(node_membership_epoch) FROM eghil_runtime_fleet_member_events WHERE authority_key=? AND node_id=?")
            .bind(authority).bind(node).fetch_one(&mut **tx).await.map_err(|e|Self::err("verify KF19 member event continuity",e))?;
        if count != current.membership_epoch
            || first != Some(1)
            || last != Some(Self::to_i64(current.membership_epoch, "member epoch")?)
        {
            return Err(AppError::persistence(
                "KF19 member event history is incomplete or discontinuous",
            ));
        }
        let latest:Option<FleetMemberLatestRow>=sqlx::query_as("SELECT status,node_incarnation_id,protocol_version,capabilities_sha256,failure_code FROM eghil_runtime_fleet_member_events WHERE authority_key=? AND node_id=? AND node_membership_epoch=?")
            .bind(authority).bind(node).bind(Self::to_i64(current.membership_epoch,"member epoch")?).fetch_optional(&mut **tx).await.map_err(|e|Self::err("read latest immutable KF19 member event",e))?;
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
        tx: &mut Transaction<'_, MySql>,
        authority: &str,
        node: &str,
    ) -> Result<Option<RuntimeFleetMemberRecord>, AppError> {
        let query = format!(
            "{} WHERE authority_key=? AND node_id=? FOR UPDATE",
            Self::SELECT_MEMBER
        );
        let row = sqlx::query(&query)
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
        tx: &mut Transaction<'_, MySql>,
        authority: &str,
    ) -> Result<Vec<RuntimeFleetMemberRecord>, AppError> {
        let query = format!(
            "{} WHERE authority_key=? ORDER BY node_id",
            Self::SELECT_MEMBER
        );
        let rows = sqlx::query(&query)
            .bind(authority)
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| Self::err("read KF19 inventory", e))?;
        let mut records = Vec::with_capacity(rows.len());
        for row in &rows {
            let record = Self::decode(row)?;
            Self::verify_member_event_tx(tx, authority, &record.node_id, &record).await?;
            records.push(record);
        }
        Ok(records)
    }
    async fn safety(
        tx: &mut Transaction<'_, MySql>,
        t: &RuntimeFleetMembershipTransition,
    ) -> Result<(), AppError> {
        match t.next_status {
            RuntimeFleetMemberStatus::Serving => {
                let incarnation = t
                    .node_incarnation_id
                    .ok_or_else(|| AppError::validation("serving member requires incarnation"))?;
                let ok:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM eghil_runtime_serving_nodes n JOIN eghil_runtime_serving_admission_leases l ON l.authority_key=n.authority_key AND l.node_id=n.node_id AND l.node_incarnation_id=n.node_incarnation_id AND l.activation_id=n.activation_id WHERE n.authority_key=? AND n.node_id=? AND n.node_incarnation_id=? AND n.status='serving' AND l.lease_expires_at>UTC_TIMESTAMP(6))")
                    .bind(&t.authority_key).bind(&t.node_id).bind(incarnation).fetch_one(&mut **tx).await.map_err(|e|Self::err("verify KF18 evidence before KF19 serving status",e))?;
                if !ok {
                    return Err(AppError::conflict("KF19 member cannot become serving without exact KF18 serving evidence and a live admission lease"));
                }
            }
            RuntimeFleetMemberStatus::Drained | RuntimeFleetMemberStatus::Retired => {
                let live:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM eghil_runtime_serving_admission_leases WHERE authority_key=? AND node_id=? AND lease_expires_at>UTC_TIMESTAMP(6))")
                    .bind(&t.authority_key).bind(&t.node_id).fetch_one(&mut **tx).await.map_err(|e|Self::err("verify KF19 member has no live lease",e))?;
                if live {
                    return Err(AppError::conflict(
                        "KF19 member cannot be drained or retired while its serving lease is live",
                    ));
                }
            }
            RuntimeFleetMemberStatus::Quarantined => {
                // Preserve the outstanding DB lease expiry. The member state
                // rejects every new acquire/renew; retaining the original
                // expiry ensures the KF18 local deadline (earlier than DB
                // expiry) elapses before a later retirement/cutover can pass.
            }
            _ => {}
        }
        Ok(())
    }
    async fn read_status_tx(
        tx: &mut Transaction<'_, MySql>,
        authority: &str,
    ) -> Result<Option<RuntimeServingFleetStatus>, AppError> {
        let head:Option<(i64,bool,Option<String>,bool)>=sqlx::query_as("SELECT membership_epoch,legacy_bridge_sealed,inventory_sha256,inventory_complete FROM eghil_runtime_fleet_heads WHERE authority_key=? FOR SHARE").bind(authority).fetch_optional(&mut **tx).await.map_err(|e|Self::err("read KF19 fleet head",e))?;
        let Some((epoch, sealed, stored, stored_complete)) = head else {
            return Ok(None);
        };
        // A fleet-head increment is paired with exactly one immutable event:
        // member transition, initial seal, or inventory re-attestation.
        let (event_count,distinct_count,first_epoch,last_epoch):(u64,u64,Option<i64>,Option<i64>)=sqlx::query_as(
            "SELECT COUNT(*),COUNT(DISTINCT fleet_epoch),MIN(fleet_epoch),MAX(fleet_epoch) FROM (SELECT fleet_epoch FROM eghil_runtime_fleet_member_events WHERE authority_key=? UNION ALL SELECT fleet_epoch FROM eghil_runtime_fleet_head_events WHERE authority_key=?) AS kf19_events"
        ).bind(authority).bind(authority).fetch_one(&mut **tx).await.map_err(|e|Self::err("verify KF19 fleet event continuity",e))?;
        let expected_events =
            u64::try_from(epoch.checked_sub(1).ok_or_else(|| {
                AppError::persistence("KF19 fleet epoch is below its initial value")
            })?)
            .map_err(|_| AppError::persistence("invalid KF19 expected event count"))?;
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
            let latest:Option<(String,String)>=sqlx::query_as("SELECT event_kind,inventory_sha256 FROM eghil_runtime_fleet_head_events WHERE authority_key=? ORDER BY fleet_epoch DESC LIMIT 1")
                .bind(authority).fetch_optional(&mut **tx).await.map_err(|e|Self::err("verify KF19 head seal event",e))?;
            let Some((kind, event_digest)) = latest else {
                return Err(AppError::persistence(
                    "KF19 sealed fleet has no immutable head event",
                ));
            };
            if !matches!(kind.as_str(), "legacy_bridge_sealed" | "inventory_attested")
                || stored.as_deref() != Some(event_digest.as_str())
            {
                return Err(AppError::persistence(
                    "KF19 sealed fleet head does not match its latest immutable inventory event",
                ));
            }
        }
        let digest = fleet_inventory_sha256(&members)?;
        let inventory_complete = stored_complete && stored.as_deref() == Some(digest.as_str());
        let total = members.len() as u64;
        let serving = members
            .iter()
            .filter(|m| m.status == RuntimeFleetMemberStatus::Serving)
            .count() as u64;
        let retired = members
            .iter()
            .filter(|m| m.status == RuntimeFleetMemberStatus::Retired)
            .count() as u64;
        let status = RuntimeServingFleetStatus {
            authority_key: authority.into(),
            membership_epoch: Self::from_i64(epoch, "fleet epoch")?,
            member_count: total,
            serving_count: serving,
            retired_count: retired,
            blocked_count: total.saturating_sub(serving).saturating_sub(retired),
            inventory_sha256: digest,
            inventory_complete,
            legacy_bridge_sealed: sealed,
        };
        status.validate()?;
        Ok(Some(status))
    }
}

impl RuntimeServingFleetAuthority for MySqlRuntimeServingFleetAuthority {
    fn read_member<'a>(
        &'a self,
        authority: &'a str,
        node: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeFleetMemberRecord>, AppError>> {
        Box::pin(async move {
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF19 member read", e))?;
            let v = Self::read_member_tx(&mut tx, authority, node).await?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF19 member read", e))?;
            Ok(v)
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
            sqlx::query("INSERT INTO eghil_runtime_fleet_heads(authority_key) VALUES(?) ON DUPLICATE KEY UPDATE authority_key=VALUES(authority_key)").bind(&t.authority_key).execute(&mut *tx).await.map_err(|e|Self::err("ensure KF19 fleet head",e))?;
            let _:i64=sqlx::query_scalar("SELECT membership_epoch FROM eghil_runtime_fleet_heads WHERE authority_key=? FOR UPDATE").bind(&t.authority_key).fetch_one(&mut *tx).await.map_err(|e|Self::err("lock KF19 fleet head",e))?;
            let duplicate:Option<String>=sqlx::query_scalar("SELECT request_payload_sha256 FROM eghil_runtime_fleet_member_events WHERE authority_key=? AND operation_id=?").bind(&t.authority_key).bind(t.operation_id).fetch_optional(&mut *tx).await.map_err(|e|Self::err("check KF19 idempotency",e))?;
            if let Some(old) = duplicate {
                if old != payload {
                    return Err(AppError::conflict(
                        "KF19 operation id reused with conflicting payload",
                    ));
                }
                let record = Self::read_member_tx(&mut tx, &t.authority_key, &t.node_id)
                    .await?
                    .ok_or_else(|| {
                        AppError::persistence("KF19 idempotent transition has no projection")
                    })?;
                tx.commit()
                    .await
                    .map_err(|e| Self::err("commit KF19 idempotent read", e))?;
                return Ok(record);
            }
            let current = Self::read_member_tx(&mut tx, &t.authority_key, &t.node_id).await?;
            validate_fleet_transition(current.as_ref(), &t)?;
            Self::safety(&mut tx, &t).await?;
            let node_epoch = current.as_ref().map_or(Ok(1), |r| {
                r.membership_epoch
                    .checked_add(1)
                    .ok_or_else(|| AppError::persistence("KF19 member epoch exhausted"))
            })?;
            if current.is_some() {
                sqlx::query("UPDATE eghil_runtime_fleet_members SET status=?,membership_epoch=?,node_incarnation_id=?,protocol_version=?,capabilities_sha256=?,failure_code=?,updated_at=UTC_TIMESTAMP(6) WHERE authority_key=? AND node_id=?")
                .bind(t.next_status.as_str()).bind(Self::to_i64(node_epoch,"node epoch")?).bind(t.node_incarnation_id).bind(Self::protocol_i32(t.protocol_version)?).bind(&t.capabilities_sha256).bind(&t.failure_code).bind(&t.authority_key).bind(&t.node_id).execute(&mut *tx).await.map_err(|e|Self::err("update KF19 member projection",e))?;
            } else {
                sqlx::query("INSERT INTO eghil_runtime_fleet_members(authority_key,node_id,status,membership_epoch,node_incarnation_id,protocol_version,capabilities_sha256,failure_code,updated_at) VALUES(?,?,?,?,?,?,?,?,UTC_TIMESTAMP(6))")
                .bind(&t.authority_key).bind(&t.node_id).bind(t.next_status.as_str()).bind(Self::to_i64(node_epoch,"node epoch")?).bind(t.node_incarnation_id).bind(Self::protocol_i32(t.protocol_version)?).bind(&t.capabilities_sha256).bind(&t.failure_code).execute(&mut *tx).await.map_err(|e|Self::err("insert KF19 member projection",e))?;
            }
            sqlx::query("UPDATE eghil_runtime_fleet_heads SET membership_epoch=membership_epoch+1,updated_at=UTC_TIMESTAMP(6) WHERE authority_key=?").bind(&t.authority_key).execute(&mut *tx).await.map_err(|e|Self::err("advance KF19 fleet epoch",e))?;
            let fleet_epoch: i64 = sqlx::query_scalar(
                "SELECT membership_epoch FROM eghil_runtime_fleet_heads WHERE authority_key=?",
            )
            .bind(&t.authority_key)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| Self::err("read KF19 fleet epoch", e))?;
            sqlx::query("INSERT INTO eghil_runtime_fleet_member_events(authority_key,node_id,node_membership_epoch,fleet_epoch,operation_id,status,node_incarnation_id,protocol_version,capabilities_sha256,failure_code,request_payload_sha256) VALUES(?,?,?,?,?,?,?,?,?,?,?)")
                .bind(&t.authority_key).bind(&t.node_id).bind(Self::to_i64(node_epoch,"node epoch")?).bind(fleet_epoch).bind(t.operation_id).bind(t.next_status.as_str()).bind(t.node_incarnation_id).bind(Self::protocol_i32(t.protocol_version)?).bind(&t.capabilities_sha256).bind(&t.failure_code).bind(payload)
                .execute(&mut *tx).await.map_err(|e|Self::err("append KF19 member event",e))?;
            let query = format!(
                "{} WHERE authority_key=? AND node_id=?",
                Self::SELECT_MEMBER
            );
            let row = sqlx::query(&query)
                .bind(&t.authority_key)
                .bind(&t.node_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| Self::err("read updated KF19 member", e))?;
            let result = Self::decode(&row)?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF19 member transition", e))?;
            Ok(result)
        })
    }
    fn read_status<'a>(
        &'a self,
        authority: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeServingFleetStatus>, AppError>> {
        Box::pin(async move {
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF19 status read", e))?;
            let value = Self::read_status_tx(&mut tx, authority).await?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF19 status read", e))?;
            Ok(value)
        })
    }
    fn seal_legacy_bridge<'a>(
        &'a self,
        authority: &'a str,
        expected_epoch: u64,
        expected_digest: &'a str,
    ) -> BoxFuture<'a, Result<RuntimeServingFleetStatus, AppError>> {
        Box::pin(async move {
            if expected_digest.len() != 64
                || !expected_digest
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
                .map_err(|e| Self::err("begin KF19 legacy seal", e))?;
            sqlx::query("INSERT INTO eghil_runtime_fleet_heads(authority_key) VALUES(?) ON DUPLICATE KEY UPDATE authority_key=VALUES(authority_key)").bind(authority).execute(&mut *tx).await.map_err(|e|Self::err("ensure KF19 head",e))?;
            let(epoch,sealed,stored,stored_complete):(i64,bool,Option<String>,bool)=sqlx::query_as("SELECT membership_epoch,legacy_bridge_sealed,inventory_sha256,inventory_complete FROM eghil_runtime_fleet_heads WHERE authority_key=? FOR UPDATE").bind(authority).fetch_one(&mut *tx).await.map_err(|e|Self::err("lock KF19 head for seal",e))?;
            let members = Self::read_members_tx(&mut tx, authority).await?;
            let digest = fleet_inventory_sha256(&members)?;
            if sealed
                && stored_complete
                && stored.as_deref() == Some(expected_digest)
                && digest == expected_digest
            {
                let v = Self::read_status_tx(&mut tx, authority)
                    .await?
                    .ok_or_else(|| AppError::persistence("sealed KF19 head missing"))?;
                tx.commit()
                    .await
                    .map_err(|e| Self::err("commit idempotent KF19 seal", e))?;
                return Ok(v);
            }
            if Self::from_i64(epoch, "fleet epoch")? != expected_epoch
                || members.is_empty()
                || digest != expected_digest
            {
                return Err(AppError::conflict(
                    "KF19 fleet changed or inventory digest does not match reviewed inventory",
                ));
            }
            for m in &members {
                match m.status{
                RuntimeFleetMemberStatus::Serving=>{let inc=m.node_incarnation_id.ok_or_else(||AppError::persistence("serving member lacks incarnation"))?;let ok:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM eghil_runtime_serving_nodes n JOIN eghil_runtime_serving_admission_leases l ON l.authority_key=n.authority_key AND l.node_id=n.node_id AND l.node_incarnation_id=n.node_incarnation_id AND l.activation_id=n.activation_id WHERE n.authority_key=? AND n.node_id=? AND n.node_incarnation_id=? AND n.status='serving' AND l.lease_expires_at>UTC_TIMESTAMP(6))").bind(authority).bind(&m.node_id).bind(inc).fetch_one(&mut *tx).await.map_err(|e|Self::err("verify serving lease during seal",e))?;if !ok{return Err(AppError::conflict("KF19 seal requires exact live KF18 serving evidence for every serving member"));}},
                RuntimeFleetMemberStatus::Retired=>{let live:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM eghil_runtime_serving_admission_leases WHERE authority_key=? AND node_id=? AND lease_expires_at>UTC_TIMESTAMP(6))").bind(authority).bind(&m.node_id).fetch_one(&mut *tx).await.map_err(|e|Self::err("verify retired node lease",e))?;if live{return Err(AppError::conflict("retired node still has a live lease"));}},
                RuntimeFleetMemberStatus::Enrolled|RuntimeFleetMemberStatus::Drained if sealed=>{},
                _=>return Err(AppError::conflict("KF19 cannot seal while any expected node is not serving or retired; re-attestation after sealing permits enrolled or drained nodes")),
            }
            }
            sqlx::query("UPDATE eghil_runtime_fleet_heads SET membership_epoch=membership_epoch+1,inventory_sha256=?,inventory_complete=TRUE,legacy_bridge_sealed=TRUE,sealed_at=COALESCE(sealed_at,UTC_TIMESTAMP(6)),updated_at=UTC_TIMESTAMP(6) WHERE authority_key=?").bind(expected_digest).bind(authority).execute(&mut *tx).await.map_err(|e|Self::err("seal KF19 legacy bridge",e))?;
            let new_epoch: i64 = sqlx::query_scalar(
                "SELECT membership_epoch FROM eghil_runtime_fleet_heads WHERE authority_key=?",
            )
            .bind(authority)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| Self::err("read sealed epoch", e))?;
            let event_kind = if sealed {
                "inventory_attested"
            } else {
                "legacy_bridge_sealed"
            };
            sqlx::query("INSERT INTO eghil_runtime_fleet_head_events(authority_key,fleet_epoch,event_kind,inventory_sha256,actor) VALUES(?,?,?, ?,CURRENT_USER())").bind(authority).bind(new_epoch).bind(event_kind).bind(expected_digest).execute(&mut *tx).await.map_err(|e|Self::err("append KF19 seal event",e))?;
            let status = Self::read_status_tx(&mut tx, authority)
                .await?
                .ok_or_else(|| AppError::persistence("KF19 head missing after seal"))?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF19 seal", e))?;
            Ok(status)
        })
    }
    fn assert_node_eligible<'a>(
        &'a self,
        authority: &'a str,
        node: &'a str,
        incarnation: Uuid,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF19 eligibility check", e))?;
            // Lock order is fleet head then member projection. This serializes
            // preflight with membership transitions and checks immutable history.
            let status = Self::read_status_tx(&mut tx, authority)
                .await?
                .ok_or_else(|| AppError::denied("KF19 fleet head is not initialized"))?;
            if status.legacy_bridge_sealed && !status.inventory_complete {
                return Err(AppError::denied(
                    "KF19 sealed inventory is incomplete or has a stale roster digest",
                ));
            }
            let member = Self::read_member_tx(&mut tx, authority, node)
                .await?
                .ok_or_else(|| {
                    AppError::denied("node is absent from authoritative KF19 inventory")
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
                    "node is not enrolled for this process incarnation and KF19 protocol",
                ));
            }
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF19 eligibility check", e))?;
            Ok(())
        })
    }
}

