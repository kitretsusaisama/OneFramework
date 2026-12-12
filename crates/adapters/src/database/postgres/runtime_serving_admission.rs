//! PostgreSQL DB-clock lease for serving-node ingress (KF18).

use eghil_contracts::{RuntimeServingAdmissionAuthority, RuntimeServingAdmissionLease};
use eghil_foundation::{futures::BoxFuture, AppError};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

// The wide `sqlx::query_as` row tuples are named here: they are longer than
// the queries they describe, and clippy refuses to let them appear inline.
type ServingNodeEventRow = (String, Uuid, Uuid, i64, i64, i64, String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>);
type FleetMemberRow = (String, Option<Uuid>, i32, i64, Option<String>, Option<String>);
type FleetMemberLatestRow = (String, Option<Uuid>, i32, Option<String>, Option<String>);
type ServingAdmissionLeaseRow = (Uuid, Uuid, Uuid, i64, i64, i64, String, bool);

#[derive(Clone)]
pub struct PgRuntimeServingAdmissionAuthority {
    pool: PgPool,
}

impl PgRuntimeServingAdmissionAuthority {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
    fn err(context: &str, error: impl std::fmt::Display) -> AppError {
        AppError::persistence(format!("{context}: {error}"))
    }
    fn ttl(value: u64) -> Result<i64, AppError> {
        i64::try_from(value)
            .map_err(|_| AppError::validation("serving admission TTL exceeds SQL range"))
    }

    async fn verify_head(
        tx: &mut Transaction<'_, Postgres>,
        lease: &RuntimeServingAdmissionLease,
        require_serving: bool,
    ) -> Result<(), AppError> {
        let i = &lease.identity;
        let row = sqlx::query("SELECT event_sequence,fencing_epoch,active_generation,active_sha256,active_activation_id,pending_activation_id,status FROM eghil_runtime_activation_heads WHERE authority_key=$1 FOR SHARE")
            .bind(&i.authority_key).fetch_optional(&mut **tx).await.map_err(|e| Self::err("read KF17 head for admission lease", e))?
            .ok_or_else(|| AppError::conflict("runtime activation authority head does not exist"))?;
        let seq: i64 = row
            .try_get("event_sequence")
            .map_err(|e| Self::err("decode KF17 event sequence", e))?;
        let fence: i64 = row
            .try_get("fencing_epoch")
            .map_err(|e| Self::err("decode KF17 fencing epoch", e))?;
        let generation: Option<i64> = row
            .try_get("active_generation")
            .map_err(|e| Self::err("decode KF17 active generation", e))?;
        let digest: Option<String> = row
            .try_get("active_sha256")
            .map_err(|e| Self::err("decode KF17 active digest", e))?;
        let activation_id: Option<Uuid> = row
            .try_get("active_activation_id")
            .map_err(|e| Self::err("decode KF17 activation id", e))?;
        let pending: Option<Uuid> = row
            .try_get("pending_activation_id")
            .map_err(|e| Self::err("decode KF17 pending activation", e))?;
        let status: String = row
            .try_get("status")
            .map_err(|e| Self::err("decode KF17 status", e))?;
        if pending.is_some()
            || status != "active"
            || seq < i64::try_from(i.authority_event_sequence).unwrap_or(i64::MAX)
            || fence < i64::try_from(i.fencing_epoch).unwrap_or(i64::MAX)
            || generation != Some(i64::try_from(i.generation.generation).unwrap_or(-1))
            || digest.as_deref() != Some(i.generation.sha256.as_str())
            || activation_id != Some(i.activation_id)
        {
            return Err(AppError::conflict("serving admission lease rejected: requested activation is not the current committed KF17 head or a new activation is pending"));
        }
        let node = sqlx::query("SELECT node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,status,state_sequence,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code FROM eghil_runtime_serving_nodes WHERE authority_key=$1 AND node_id=$2 FOR SHARE")
            .bind(&i.authority_key).bind(&i.node_id).fetch_optional(&mut **tx).await.map_err(|e| Self::err("read serving node readiness projection", e))?
            .ok_or_else(|| AppError::conflict("serving node has no durable readiness record"))?;
        let incarnation: Uuid = node
            .try_get("node_incarnation_id")
            .map_err(|e| Self::err("decode serving node incarnation", e))?;
        let node_activation: Uuid = node
            .try_get("activation_id")
            .map_err(|e| Self::err("decode node activation", e))?;
        let node_sequence: i64 = node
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
            || node_sequence != i64::try_from(i.authority_event_sequence).unwrap_or(-1)
            || node_fence != i64::try_from(i.fencing_epoch).unwrap_or(-1)
            || node_generation != i64::try_from(i.generation.generation).unwrap_or(-1)
            || node_digest != i.generation.sha256
            || !matches!(node_status.as_str(), "ready" | "serving")
        {
            return Err(AppError::conflict("serving admission lease requires a durable ready record for the exact activation and node incarnation"));
        }
        let event: Option<ServingNodeEventRow> = sqlx::query_as(
            "SELECT status,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,runtime_snapshot_sha256,executable_bundle_sha256,verification_report_sha256,readiness_report_sha256,failure_code FROM eghil_runtime_serving_node_events WHERE authority_key=$1 AND node_id=$2 AND state_sequence=$3 FOR SHARE"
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
            || event_sequence != node_sequence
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
        // legacy seal. Keep the established lock order (KF17 activation head,
        // KF18 serving-node row, then KF19 fleet head): all membership
        // transitions take the fleet head FOR UPDATE, so this check and lease
        // write serialize with Draining/Quarantined/Retired transitions.
        let fleet_head: Option<(bool, bool)> = sqlx::query_as("SELECT legacy_bridge_sealed,inventory_complete FROM eghil_runtime_fleet_heads WHERE authority_key=$1 FOR SHARE")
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
            "SELECT status,node_incarnation_id,protocol_version,membership_epoch,capabilities_sha256,failure_code FROM eghil_runtime_fleet_members WHERE authority_key=$1 AND node_id=$2 FOR SHARE"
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
        let (event_count, first_epoch, last_epoch): (i64, Option<i64>, Option<i64>) = sqlx::query_as(
            "SELECT COUNT(*),MIN(node_membership_epoch),MAX(node_membership_epoch) FROM eghil_runtime_fleet_member_events WHERE authority_key=$1 AND node_id=$2"
        ).bind(&i.authority_key).bind(&i.node_id).fetch_one(&mut **tx).await
            .map_err(|e| Self::err("verify KF19 immutable membership-event continuity",e))?;
        if member_epoch <= 0
            || event_count != member_epoch
            || first_epoch != Some(1)
            || last_epoch != Some(member_epoch)
        {
            return Err(AppError::persistence(
                "KF19 fleet member event history is incomplete or discontinuous",
            ));
        }
        let latest: Option<FleetMemberLatestRow> = sqlx::query_as(
            "SELECT status,node_incarnation_id,protocol_version,capabilities_sha256,failure_code FROM eghil_runtime_fleet_member_events WHERE authority_key=$1 AND node_id=$2 AND node_membership_epoch=$3 FOR SHARE"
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
        // KF20: fleet membership alone is not a host identity proof. Require a
        // fresh, single-use-challenge attestation pinned to the active trust
        // policy, exact process incarnation, protocol and capability profile.
        let trusted: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM eghil_runtime_fleet_host_attestations a JOIN eghil_runtime_fleet_trust_policies p ON p.authority_key=a.authority_key JOIN eghil_runtime_fleet_expected_host_identities eb ON eb.authority_key=a.authority_key AND eb.node_id=a.node_id AND eb.identity_epoch=a.host_identity_epoch AND eb.host_identity_issuer=a.host_identity_issuer AND eb.host_identity_sha256=a.host_identity_sha256 WHERE a.authority_key=$1 AND a.node_id=$2 AND a.node_incarnation_id=$3 AND a.protocol_version>=p.minimum_protocol_version AND a.capabilities_sha256=$4 AND a.trust_root_sha256=p.trust_root_sha256 AND a.policy_epoch=p.policy_epoch AND a.expires_at>clock_timestamp() AND a.issued_at<=clock_timestamp()+((p.clock_skew_allowance_ms::bigint)*INTERVAL '1 millisecond') AND a.issued_at>=clock_timestamp()-((p.max_attestation_age_ms::bigint+p.clock_skew_allowance_ms::bigint)*INTERVAL '1 millisecond') AND (NOT p.require_hardware_backed OR a.hardware_backed) AND a.host_identity_issuer=ANY(p.allowed_identity_issuers) AND (p.required_runtime_measurement_sha256 IS NULL OR a.runtime_measurement_sha256=p.required_runtime_measurement_sha256))")
            .bind(&i.authority_key).bind(&i.node_id).bind(i.node_incarnation_id).bind(member_capabilities.as_deref().unwrap_or_default())
            .fetch_one(&mut **tx).await.map_err(|e| Self::err("verify KF20 fresh host attestation against active trust policy",e))?;
        if !trusted {
            return Err(AppError::denied("KF20 serving admission requires a fresh, policy-current, challenge-bound host attestation"));
        }
        Ok(())
    }

    async fn verify_platform_role(tx: &mut Transaction<'_, Postgres>) -> Result<(), AppError> {
        let role: String = sqlx::query_scalar("SELECT current_user")
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| Self::err("verify platform database role", e))?;
        if role != "eghil_platform" {
            return Err(AppError::denied(
                "serving admission lease requires eghil_platform database role",
            ));
        }
        Ok(())
    }
}

impl RuntimeServingAdmissionAuthority for PgRuntimeServingAdmissionAuthority {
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
                .map_err(|e| Self::err("begin admission lease acquisition", e))?;
            Self::verify_platform_role(&mut tx).await?;
            Self::verify_head(&mut tx, &lease, false).await?;
            let i = &lease.identity;
            let existing: Option<ServingAdmissionLeaseRow> = sqlx::query_as(
                "SELECT lease_id,node_incarnation_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,lease_expires_at > clock_timestamp() FROM eghil_runtime_serving_admission_leases WHERE authority_key=$1 AND node_id=$2 FOR UPDATE"
            ).bind(&i.authority_key).bind(&i.node_id).fetch_optional(&mut *tx).await
                .map_err(|e| Self::err("lock existing serving admission lease", e))?;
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
                        // The same lease id identifies a retry of an uncertain
                        // acquisition. Refresh from the DB clock so the caller's
                        // newly anchored local deadline can never outlive the
                        // old, possibly nearly-expired row.
                        let refreshed = sqlx::query("UPDATE eghil_runtime_serving_admission_leases SET lease_expires_at=clock_timestamp()+($10::bigint * INTERVAL '1 millisecond'),updated_at=clock_timestamp() WHERE authority_key=$1 AND node_id=$2 AND node_incarnation_id=$3 AND lease_id=$4 AND activation_id=$5 AND authority_event_sequence=$6 AND fencing_epoch=$7 AND generation=$8 AND manifest_sha256=$9 AND lease_expires_at > clock_timestamp()")
                            .bind(&i.authority_key).bind(&i.node_id).bind(i.node_incarnation_id).bind(lease.lease_id).bind(i.activation_id)
                            .bind(i64::try_from(i.authority_event_sequence).map_err(|_| AppError::validation("authority sequence exceeds SQL BIGINT"))?)
                            .bind(i64::try_from(i.fencing_epoch).map_err(|_| AppError::validation("fencing epoch exceeds SQL BIGINT"))?)
                            .bind(i64::try_from(i.generation.generation).map_err(|_| AppError::validation("generation exceeds SQL BIGINT"))?)
                            .bind(&i.generation.sha256).bind(Self::ttl(lease.ttl_millis)?)
                            .execute(&mut *tx).await.map_err(|e| Self::err("refresh idempotent serving admission lease", e))?;
                        if refreshed.rows_affected() != 1 {
                            return Err(AppError::conflict(
                                "idempotent serving admission lease expired during refresh",
                            ));
                        }
                        tx.commit().await.map_err(|e| {
                            Self::err("commit idempotent admission lease refresh", e)
                        })?;
                        return Ok(());
                    }
                    return Err(AppError::conflict("another admission lease with a different activation identity is still live for this node"));
                }
            }
            let result = sqlx::query(
                "INSERT INTO eghil_runtime_serving_admission_leases (authority_key,node_id,node_incarnation_id,lease_id,activation_id,authority_event_sequence,fencing_epoch,generation,manifest_sha256,lease_expires_at,updated_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,clock_timestamp()+($10::bigint * INTERVAL '1 millisecond'),clock_timestamp()) ON CONFLICT (authority_key,node_id) DO UPDATE SET node_incarnation_id=EXCLUDED.node_incarnation_id,lease_id=EXCLUDED.lease_id,activation_id=EXCLUDED.activation_id,authority_event_sequence=EXCLUDED.authority_event_sequence,fencing_epoch=EXCLUDED.fencing_epoch,generation=EXCLUDED.generation,manifest_sha256=EXCLUDED.manifest_sha256,lease_expires_at=EXCLUDED.lease_expires_at,updated_at=clock_timestamp() WHERE eghil_runtime_serving_admission_leases.lease_expires_at <= clock_timestamp()"
            ).bind(&i.authority_key).bind(&i.node_id).bind(i.node_incarnation_id).bind(lease.lease_id).bind(i.activation_id)
                .bind(i64::try_from(i.authority_event_sequence).map_err(|_| AppError::validation("authority sequence exceeds SQL BIGINT"))?)
                .bind(i64::try_from(i.fencing_epoch).map_err(|_| AppError::validation("fencing epoch exceeds SQL BIGINT"))?)
                .bind(i64::try_from(i.generation.generation).map_err(|_| AppError::validation("generation exceeds SQL BIGINT"))?)
                .bind(&i.generation.sha256).bind(Self::ttl(lease.ttl_millis)?)
                .execute(&mut *tx).await.map_err(|e| Self::err("persist serving admission lease", e))?;
            if result.rows_affected() != 1 {
                return Err(AppError::conflict(
                    "serving admission lease changed concurrently",
                ));
            }
            tx.commit()
                .await
                .map_err(|e| Self::err("commit serving admission lease acquisition", e))?;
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
                .map_err(|e| Self::err("begin serving admission lease renewal", e))?;
            Self::verify_platform_role(&mut tx).await?;
            Self::verify_head(&mut tx, &lease, true).await?;
            let i = &lease.identity;
            let result = sqlx::query("UPDATE eghil_runtime_serving_admission_leases SET lease_expires_at=clock_timestamp()+($10::bigint * INTERVAL '1 millisecond'),updated_at=clock_timestamp() WHERE authority_key=$1 AND node_id=$2 AND node_incarnation_id=$3 AND lease_id=$4 AND activation_id=$5 AND authority_event_sequence=$6 AND fencing_epoch=$7 AND generation=$8 AND manifest_sha256=$9 AND lease_expires_at > clock_timestamp()")
                .bind(&i.authority_key).bind(&i.node_id).bind(i.node_incarnation_id).bind(lease.lease_id).bind(i.activation_id)
                .bind(i64::try_from(i.authority_event_sequence).map_err(|_| AppError::validation("authority sequence exceeds SQL BIGINT"))?)
                .bind(i64::try_from(i.fencing_epoch).map_err(|_| AppError::validation("fencing epoch exceeds SQL BIGINT"))?)
                .bind(i64::try_from(i.generation.generation).map_err(|_| AppError::validation("generation exceeds SQL BIGINT"))?)
                .bind(&i.generation.sha256).bind(Self::ttl(lease.ttl_millis)?).execute(&mut *tx).await.map_err(|e| Self::err("renew serving admission lease", e))?;
            if result.rows_affected() != 1 {
                return Err(AppError::conflict(
                    "serving admission lease is absent, expired, or superseded",
                ));
            }
            tx.commit()
                .await
                .map_err(|e| Self::err("commit serving admission lease renewal", e))?;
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
                .map_err(|e| Self::err("begin serving admission lease release", e))?;
            Self::verify_platform_role(&mut tx).await?;
            let result = sqlx::query("UPDATE eghil_runtime_serving_admission_leases SET lease_expires_at=clock_timestamp(),updated_at=clock_timestamp() WHERE authority_key=$1 AND node_id=$2 AND node_incarnation_id=$3 AND lease_id=$4")
                .bind(authority_key).bind(node_id).bind(node_incarnation_id).bind(lease_id).execute(&mut *tx).await.map_err(|e| Self::err("release serving admission lease", e))?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit serving admission lease release", e))?;
            Ok(result.rows_affected() == 1)
        })
    }
}

