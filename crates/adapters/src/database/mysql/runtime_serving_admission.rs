//! MySQL/InnoDB DB-clock lease for serving-node ingress (KF18).

use eghil_contracts::{RuntimeServingAdmissionAuthority, RuntimeServingAdmissionLease};
use eghil_foundation::{futures::BoxFuture, AppError};
use sqlx::{MySql, MySqlPool, Row, Transaction};
use uuid::Uuid;

// Wide `sqlx::query_as` row tuple, named because it is longer than the query
// that produces it and clippy refuses to let it appear inline.
type ServingNodeEventRow = (String, Uuid, Uuid, i64, i64, i64, String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>);
type FleetMemberRow = (String, Option<Uuid>, i32, i64, Option<String>, Option<String>);
type FleetMemberLatestRow = (String, Option<Uuid>, i32, Option<String>, Option<String>);
type ServingAdmissionLeaseRow = (Uuid, Uuid, Uuid, i64, i64, i64, String, bool);

#[derive(Clone)]
pub struct MySqlRuntimeServingAdmissionAuthority {
    pool: MySqlPool,
}

impl MySqlRuntimeServingAdmissionAuthority {
    pub fn new(pool: MySqlPool) -> Self {
        Self { pool }
    }
    fn err(context: &str, error: impl std::fmt::Display) -> AppError {
        AppError::persistence(format!("{context}: {error}"))
    }
    fn ttl_micros(ms: u64) -> Result<i64, AppError> {
        i64::try_from(ms.saturating_mul(1_000))
            .map_err(|_| AppError::validation("serving lease TTL exceeds MySQL interval range"))
    }

    async fn verify_head(
        tx: &mut Transaction<'_, MySql>,
        lease: &RuntimeServingAdmissionLease,
        require_serving: bool,
    ) -> Result<(), AppError> {
        let i = &lease.identity;
        let row = sqlx::query("SELECT event_sequence,fencing_epoch,active_generation,active_sha256,active_activation_id,pending_activation_id,status FROM eghil_runtime_activation_heads WHERE authority_key=? FOR SHARE")
            .bind(&i.authority_key).fetch_optional(&mut **tx).await.map_err(|e| Self::err("read KF17 head for admission lease", e))?
            .ok_or_else(|| AppError::conflict("runtime activation authority head does not exist"))?;
        let seq: i64 = row
            .try_get("event_sequence")
            .map_err(|e| Self::err("decode head event sequence", e))?;
        let fence: i64 = row
            .try_get("fencing_epoch")
            .map_err(|e| Self::err("decode head fence", e))?;
        let generation: Option<i64> = row
            .try_get("active_generation")
            .map_err(|e| Self::err("decode active generation", e))?;
        let digest: Option<String> = row
            .try_get("active_sha256")
            .map_err(|e| Self::err("decode active digest", e))?;
        let activation: Option<Uuid> = row
            .try_get("active_activation_id")
            .map_err(|e| Self::err("decode activation id", e))?;
        let pending: Option<Uuid> = row
            .try_get("pending_activation_id")
            .map_err(|e| Self::err("decode pending activation", e))?;
        let status: String = row
            .try_get("status")
            .map_err(|e| Self::err("decode head status", e))?;
        if pending.is_some()
            || status != "active"
            || seq < i64::try_from(i.authority_event_sequence).unwrap_or(i64::MAX)
            || fence < i64::try_from(i.fencing_epoch).unwrap_or(i64::MAX)
            || generation != Some(i64::try_from(i.generation.generation).unwrap_or(-1))
            || digest.as_deref() != Some(i.generation.sha256.as_str())
            || activation != Some(i.activation_id)
        {
            return Err(AppError::conflict("serving admission lease rejected: target is not the committed KF17 head or a newer activation is pending"));
        }

        let node = sqlx::query("SELECT node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,status,state_sequence,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code FROM eghil_runtime_serving_nodes WHERE authority_key=? AND node_id=? FOR SHARE")
            .bind(&i.authority_key).bind(&i.node_id).fetch_optional(&mut **tx).await.map_err(|e| Self::err("read node readiness projection", e))?
            .ok_or_else(|| AppError::conflict("serving node has no durable readiness projection"))?;
        let incarnation: Uuid = node
            .try_get("node_incarnation_id")
            .map_err(|e| Self::err("decode node incarnation", e))?;
        let node_activation: Uuid = node
            .try_get("activation_id")
            .map_err(|e| Self::err("decode node activation", e))?;
        let node_seq: i64 = node
            .try_get("authority_event_sequence")
            .map_err(|e| Self::err("decode node authority sequence", e))?;
        let node_fence: i64 = node
            .try_get("fencing_epoch")
            .map_err(|e| Self::err("decode node fence", e))?;
        let node_generation: i64 = node
            .try_get("generation")
            .map_err(|e| Self::err("decode node generation", e))?;
        let node_digest: String = node
            .try_get("manifest_sha256")
            .map_err(|e| Self::err("decode node manifest digest", e))?;
        let node_status: String = node
            .try_get("status")
            .map_err(|e| Self::err("decode node status", e))?;
        let node_state_sequence: i64 = node
            .try_get("state_sequence")
            .map_err(|e| Self::err("decode node state sequence", e))?;
        let node_snapshot: Option<String> = node
            .try_get("runtime_snapshot_sha256")
            .map_err(|e| Self::err("decode node snapshot digest", e))?;
        let node_executable: Option<String> = node
            .try_get("executable_bundle_sha256")
            .map_err(|e| Self::err("decode node executable digest", e))?;
        let node_verification: Option<String> = node
            .try_get("verification_report_sha256")
            .map_err(|e| Self::err("decode node verification digest", e))?;
        let node_readiness: Option<String> = node
            .try_get("readiness_report_sha256")
            .map_err(|e| Self::err("decode node readiness digest", e))?;
        let node_failure: Option<String> = node
            .try_get("failure_code")
            .map_err(|e| Self::err("decode node failure code", e))?;
        if incarnation != i.node_incarnation_id
            || node_activation != i.activation_id
            || node_seq != i64::try_from(i.authority_event_sequence).unwrap_or(-1)
            || node_fence != i64::try_from(i.fencing_epoch).unwrap_or(-1)
            || node_generation != i64::try_from(i.generation.generation).unwrap_or(-1)
            || node_digest != i.generation.sha256
            || !matches!(node_status.as_str(), "ready" | "serving")
        {
            return Err(AppError::conflict("admission requires a durable ready acknowledgement for the exact activation and node incarnation"));
        }
        let event: Option<ServingNodeEventRow> = sqlx::query_as(
            "SELECT status,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code FROM eghil_runtime_serving_node_events WHERE authority_key=? AND node_id=? AND state_sequence=? FOR SHARE"
        ).bind(&i.authority_key).bind(&i.node_id).bind(node_state_sequence).fetch_optional(&mut **tx).await
            .map_err(|e| Self::err("read immutable serving readiness event", e))?;
        let Some((
            event_status,
            event_incarnation,
            event_activation,
            event_sequence,
            event_fence,
            event_generation,
            event_digest,
            event_snapshot,
            event_executable,
            event_verification,
            event_readiness,
            event_failure,
        )) = event
        else {
            return Err(AppError::persistence(
                "serving readiness projection has no matching immutable event",
            ));
        };
        if event_status != node_status
            || event_incarnation != incarnation
            || event_activation != node_activation
            || event_sequence != node_seq
            || event_fence != node_fence
            || event_generation != node_generation
            || event_digest != node_digest
            || event_snapshot != node_snapshot
            || event_executable != node_executable
            || event_verification != node_verification
            || event_readiness != node_readiness
            || event_failure != node_failure
        {
            return Err(AppError::persistence(
                "serving readiness projection does not match its latest immutable event",
            ));
        }
        // KF19 membership is authoritative before and after the irreversible
        // legacy seal. The fleet-head shared lock serializes this decision with
        // every membership transition, which locks the same row FOR UPDATE.
        let fleet_head: Option<(bool, bool)> = sqlx::query_as("SELECT legacy_bridge_sealed,inventory_complete FROM eghil_runtime_fleet_heads WHERE authority_key=? FOR SHARE")
            .bind(&i.authority_key).fetch_optional(&mut **tx).await.map_err(|e| Self::err("lock KF19 fleet retirement state",e))?;
        let Some((sealed, inventory_complete)) = fleet_head else {
            return Err(AppError::denied(
                "KF19 serving admission requires an initialized authoritative fleet head",
            ));
        };
        if sealed && !inventory_complete {
            return Err(AppError::conflict("KF19 fleet roster changed after retirement seal; all serving admission is blocked until inventory is re-attested"));
        }
        let member: Option<FleetMemberRow> = sqlx::query_as(
            "SELECT status,node_incarnation_id,protocol_version,membership_epoch,capabilities_sha256,failure_code FROM eghil_runtime_fleet_members WHERE authority_key=? AND node_id=? FOR SHARE"
        ).bind(&i.authority_key).bind(&i.node_id).fetch_optional(&mut **tx).await
            .map_err(|e| Self::err("lock KF19 fleet member for admission",e))?;
        let Some((
            member_status,
            member_incarnation,
            protocol_version,
            member_epoch,
            member_capabilities,
            member_failure,
        )) = member
        else {
            return Err(AppError::denied(
                "KF19 serving node is not in the expected fleet inventory",
            ));
        };
        let (event_count, first_epoch, last_epoch): (u64, Option<i64>, Option<i64>) = sqlx::query_as(
            "SELECT COUNT(*),MIN(node_membership_epoch),MAX(node_membership_epoch) FROM eghil_runtime_fleet_member_events WHERE authority_key=? AND node_id=?"
        ).bind(&i.authority_key).bind(&i.node_id).fetch_one(&mut **tx).await
            .map_err(|e| Self::err("verify KF19 immutable membership-event continuity",e))?;
        if member_epoch <= 0
            || event_count != u64::try_from(member_epoch).unwrap_or(u64::MAX)
            || first_epoch != Some(1)
            || last_epoch != Some(member_epoch)
        {
            return Err(AppError::persistence(
                "KF19 fleet member event history is incomplete or discontinuous",
            ));
        }
        let latest: Option<FleetMemberLatestRow> = sqlx::query_as(
            "SELECT status,node_incarnation_id,protocol_version,capabilities_sha256,failure_code FROM eghil_runtime_fleet_member_events WHERE authority_key=? AND node_id=? AND node_membership_epoch=? FOR SHARE"
        ).bind(&i.authority_key).bind(&i.node_id).bind(member_epoch).fetch_optional(&mut **tx).await
            .map_err(|e| Self::err("read latest immutable KF19 membership event",e))?;
        let Some((
            event_status,
            event_incarnation,
            event_protocol,
            event_capabilities,
            event_failure,
        )) = latest
        else {
            return Err(AppError::persistence(
                "KF19 fleet member projection has no matching immutable event",
            ));
        };
        if event_status != member_status
            || event_incarnation != member_incarnation
            || event_protocol != protocol_version
            || event_capabilities != member_capabilities
            || event_failure != member_failure
        {
            return Err(AppError::persistence(
                "KF19 fleet member projection does not match its latest immutable event",
            ));
        }
        let allowed_status = if require_serving {
            member_status == "serving"
        } else {
            matches!(member_status.as_str(), "enrolled" | "serving")
        };
        if member_incarnation != Some(i.node_incarnation_id)
            || protocol_version < 19
            || !allowed_status
        {
            return Err(AppError::denied("KF19 serving admission requires this exact process incarnation to be enrolled; renewals require Serving state"));
        }
        // KF20 host trust is independently enforced on every admission/renewal.
        let trusted: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM eghil_runtime_fleet_host_attestations a JOIN eghil_runtime_fleet_trust_policies p ON p.authority_key=a.authority_key JOIN eghil_runtime_fleet_expected_host_identities eb ON eb.authority_key=a.authority_key AND eb.node_id=a.node_id AND eb.identity_epoch=a.host_identity_epoch AND eb.host_identity_issuer=a.host_identity_issuer AND eb.host_identity_sha256=a.host_identity_sha256 WHERE a.authority_key=? AND a.node_id=? AND a.node_incarnation_id=? AND a.protocol_version>=p.minimum_protocol_version AND a.capabilities_sha256=? AND a.trust_root_sha256=p.trust_root_sha256 AND a.policy_epoch=p.policy_epoch AND a.expires_at>UTC_TIMESTAMP(6) AND a.issued_at<=DATE_ADD(UTC_TIMESTAMP(6),INTERVAL (p.clock_skew_allowance_ms*1000) MICROSECOND) AND a.issued_at>=DATE_SUB(UTC_TIMESTAMP(6),INTERVAL ((p.max_attestation_age_ms+p.clock_skew_allowance_ms)*1000) MICROSECOND) AND (p.require_hardware_backed=FALSE OR a.hardware_backed=TRUE) AND JSON_CONTAINS(p.allowed_identity_issuers,JSON_QUOTE(a.host_identity_issuer)))")
            .bind(&i.authority_key).bind(&i.node_id).bind(i.node_incarnation_id).bind(member_capabilities.as_deref().unwrap_or_default())
            .fetch_one(&mut **tx).await.map_err(|e| Self::err("verify KF20 fresh host attestation against active trust policy",e))?;
        if !trusted {
            return Err(AppError::denied("KF20 serving admission requires a fresh, policy-current, challenge-bound host attestation"));
        }
        Ok(())
    }
}

impl RuntimeServingAdmissionAuthority for MySqlRuntimeServingAdmissionAuthority {
    fn acquire<'a>(
        &'a self,
        lease: RuntimeServingAdmissionLease,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            lease.validate()?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin MySQL admission lease acquire", e))?;
            Self::verify_head(&mut tx, &lease, false).await?;
            let i = &lease.identity;
            let existing: Option<ServingAdmissionLeaseRow> = sqlx::query_as("SELECT lease_id,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,lease_expires_at > UTC_TIMESTAMP(6) FROM eghil_runtime_serving_admission_leases WHERE authority_key=? AND node_id=? FOR UPDATE")
                .bind(&i.authority_key).bind(&i.node_id).fetch_optional(&mut *tx).await.map_err(|e| Self::err("lock existing MySQL serving lease", e))?;
            if let Some((
                lease_id,
                incarnation,
                activation_id,
                sequence,
                fence,
                generation,
                digest,
                live,
            )) = existing
            {
                if live {
                    let exact = lease_id == lease.lease_id
                        && incarnation == i.node_incarnation_id
                        && activation_id == i.activation_id
                        && sequence
                            == i64::try_from(i.authority_event_sequence).map_err(|_| {
                                AppError::validation("authority sequence exceeds SQL BIGINT")
                            })?
                        && fence
                            == i64::try_from(i.fencing_epoch).map_err(|_| {
                                AppError::validation("fencing epoch exceeds SQL BIGINT")
                            })?
                        && generation
                            == i64::try_from(i.generation.generation).map_err(|_| {
                                AppError::validation("generation exceeds SQL BIGINT")
                            })?
                        && digest == i.generation.sha256;
                    if exact {
                        // Refresh an uncertain acquisition retry against the DB
                        // clock; otherwise a local deadline built from the full
                        // requested TTL could outlive the already-aging DB row.
                        let refreshed = sqlx::query("UPDATE eghil_runtime_serving_admission_leases SET lease_expires_at=DATE_ADD(UTC_TIMESTAMP(6), INTERVAL ? MICROSECOND),updated_at=UTC_TIMESTAMP(6) WHERE authority_key=? AND node_id=? AND node_incarnation_id=? AND lease_id=? AND activation_id=? AND authority_event_sequence=? AND fencing_epoch=? AND generation=? AND manifest_sha256=? AND lease_expires_at > UTC_TIMESTAMP(6)")
                            .bind(Self::ttl_micros(lease.ttl_millis)?).bind(&i.authority_key).bind(&i.node_id).bind(i.node_incarnation_id).bind(lease.lease_id).bind(i.activation_id)
                            .bind(i64::try_from(i.authority_event_sequence).map_err(|_| AppError::validation("authority sequence exceeds SQL BIGINT"))?)
                            .bind(i64::try_from(i.fencing_epoch).map_err(|_| AppError::validation("fencing epoch exceeds SQL BIGINT"))?)
                            .bind(i64::try_from(i.generation.generation).map_err(|_| AppError::validation("generation exceeds SQL BIGINT"))?)
                            .bind(&i.generation.sha256).execute(&mut *tx).await.map_err(|e| Self::err("refresh idempotent MySQL admission lease", e))?;
                        if refreshed.rows_affected() != 1 {
                            return Err(AppError::conflict(
                                "idempotent MySQL admission lease expired during refresh",
                            ));
                        }
                        tx.commit()
                            .await
                            .map_err(|e| Self::err("commit idempotent MySQL lease refresh", e))?;
                        return Ok(());
                    }
                    return Err(AppError::conflict("another admission lease with a different activation identity is live for this node"));
                }
            }
            let result = sqlx::query("INSERT INTO eghil_runtime_serving_admission_leases (authority_key,node_id,node_incarnation_id,lease_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,lease_expires_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,DATE_ADD(UTC_TIMESTAMP(6), INTERVAL ? MICROSECOND),UTC_TIMESTAMP(6)) ON DUPLICATE KEY UPDATE node_incarnation_id=IF(lease_expires_at <= UTC_TIMESTAMP(6),VALUES(node_incarnation_id),node_incarnation_id),lease_id=IF(lease_expires_at <= UTC_TIMESTAMP(6),VALUES(lease_id),lease_id),activation_id=IF(lease_expires_at <= UTC_TIMESTAMP(6),VALUES(activation_id),activation_id),authority_event_sequence=IF(lease_expires_at <= UTC_TIMESTAMP(6),VALUES(authority_event_sequence),authority_event_sequence),fencing_epoch=IF(lease_expires_at <= UTC_TIMESTAMP(6),VALUES(fencing_epoch),fencing_epoch),generation=IF(lease_expires_at <= UTC_TIMESTAMP(6),VALUES(generation),generation),manifest_sha256=IF(lease_expires_at <= UTC_TIMESTAMP(6),VALUES(manifest_sha256),manifest_sha256),lease_expires_at=IF(lease_expires_at <= UTC_TIMESTAMP(6),VALUES(lease_expires_at),lease_expires_at),updated_at=UTC_TIMESTAMP(6)")
                .bind(&i.authority_key).bind(&i.node_id).bind(i.node_incarnation_id).bind(lease.lease_id).bind(i.activation_id)
                .bind(i64::try_from(i.authority_event_sequence).map_err(|_| AppError::validation("authority sequence exceeds SQL BIGINT"))?)
                .bind(i64::try_from(i.fencing_epoch).map_err(|_| AppError::validation("fencing epoch exceeds SQL BIGINT"))?)
                .bind(i64::try_from(i.generation.generation).map_err(|_| AppError::validation("generation exceeds SQL BIGINT"))?)
                .bind(&i.generation.sha256).bind(Self::ttl_micros(lease.ttl_millis)?)
                .execute(&mut *tx).await.map_err(|e| Self::err("persist MySQL serving admission lease", e))?;
            if result.rows_affected() == 0 {
                return Err(AppError::conflict(
                    "MySQL serving admission lease changed concurrently",
                ));
            }
            tx.commit()
                .await
                .map_err(|e| Self::err("commit MySQL admission lease acquire", e))?;
            Ok(())
        })
    }
    fn renew<'a>(
        &'a self,
        lease: RuntimeServingAdmissionLease,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            lease.validate()?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin MySQL admission lease renewal", e))?;
            Self::verify_head(&mut tx, &lease, true).await?;
            let i = &lease.identity;
            let result = sqlx::query("UPDATE eghil_runtime_serving_admission_leases SET lease_expires_at=DATE_ADD(UTC_TIMESTAMP(6), INTERVAL ? MICROSECOND),updated_at=UTC_TIMESTAMP(6) WHERE authority_key=? AND node_id=? AND node_incarnation_id=? AND lease_id=? AND activation_id=? AND authority_event_sequence=? AND fencing_epoch=? AND generation=? AND manifest_sha256=? AND lease_expires_at > UTC_TIMESTAMP(6)")
                .bind(Self::ttl_micros(lease.ttl_millis)?).bind(&i.authority_key).bind(&i.node_id).bind(i.node_incarnation_id).bind(lease.lease_id).bind(i.activation_id)
                .bind(i64::try_from(i.authority_event_sequence).map_err(|_| AppError::validation("authority sequence exceeds SQL BIGINT"))?)
                .bind(i64::try_from(i.fencing_epoch).map_err(|_| AppError::validation("fencing epoch exceeds SQL BIGINT"))?)
                .bind(i64::try_from(i.generation.generation).map_err(|_| AppError::validation("generation exceeds SQL BIGINT"))?)
                .bind(&i.generation.sha256)
                .execute(&mut *tx).await.map_err(|e| Self::err("renew MySQL serving admission lease", e))?;
            if result.rows_affected() != 1 {
                return Err(AppError::conflict(
                    "MySQL serving lease is absent, expired, or superseded",
                ));
            }
            tx.commit()
                .await
                .map_err(|e| Self::err("commit MySQL admission lease renewal", e))?;
            Ok(())
        })
    }
    fn release<'a>(
        &'a self,
        authority_key: &'a str,
        node_id: &'a str,
        node_incarnation_id: Uuid,
        lease_id: Uuid,
    ) -> BoxFuture<'a, Result<bool, AppError>> {
        Box::pin(async move {
            eghil_contracts::validate_authority_key(authority_key)?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin MySQL lease release", e))?;
            let result = sqlx::query("UPDATE eghil_runtime_serving_admission_leases SET lease_expires_at=UTC_TIMESTAMP(6),updated_at=UTC_TIMESTAMP(6) WHERE authority_key=? AND node_id=? AND node_incarnation_id=? AND lease_id=?")
                .bind(authority_key).bind(node_id).bind(node_incarnation_id).bind(lease_id).execute(&mut *tx).await.map_err(|e| Self::err("release MySQL serving lease", e))?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit MySQL serving lease release", e))?;
            Ok(result.rows_affected() == 1)
        })
    }
}


