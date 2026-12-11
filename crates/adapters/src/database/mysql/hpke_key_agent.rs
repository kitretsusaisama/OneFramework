//! MySQL persistence for KF23 single-use HPKE release capabilities.
//!
//! `issuer_pool` must authenticate as the dedicated trust-verifier account;
//! `agent_pool` must authenticate as the least-privilege key-agent account.
//! Do not pass a general platform or tenant pool to this adapter.

use eghil_contracts::key_agent::{
    validate_hpke_key_lifecycle_command, ArtifactHpkeKeyLifecycleAdmin, ArtifactKeyAgentAudit,
    ArtifactKeyAgentGrantRegistrar, ArtifactKeyAgentReplayLedger,
    ArtifactReleaseCapabilityClaimsV1, HpkeKeyLifecycleCommand, HpkeKeyLifecycleMutation,
    HpkeKeyLifecycleReceipt, KeyAgentAuditEvent, KeyAgentAuditOutcome,
    KeyAgentPeerIdentityResolver, KeyAgentPeerScope, KeyAgentServiceError,
    ResolvedKeyAgentPeerIdentity,
};
use eghil_contracts::{fleet_inventory_sha256, RuntimeFleetMemberRecord, RuntimeFleetMemberStatus};
use eghil_foundation::BoxFuture;
use sha2::{Digest, Sha256};
use sqlx::{MySql, MySqlPool, Row, Transaction};
use uuid::Uuid;

const CURRENT_BINDING_SQL: &str = r#"
SELECT a.attestation_id, a.authority_key, a.node_id
FROM eghil_runtime_fleet_host_attestations a
JOIN eghil_runtime_fleet_trust_policies p ON p.authority_key=a.authority_key
JOIN eghil_runtime_fleet_expected_host_identities i
  ON i.authority_key=a.authority_key AND i.node_id=a.node_id
JOIN eghil_runtime_fleet_heads f ON f.authority_key=a.authority_key
JOIN eghil_runtime_fleet_members m ON m.authority_key=a.authority_key AND m.node_id=a.node_id
JOIN eghil_runtime_activation_heads h ON h.authority_key=a.authority_key
JOIN eghil_runtime_serving_nodes n ON n.authority_key=a.authority_key AND n.node_id=a.node_id
JOIN eghil_runtime_serving_admission_leases l ON l.authority_key=n.authority_key AND l.node_id=n.node_id
JOIN eghil_runtime_hpke_peer_certificates c
  ON c.authority_key=a.authority_key AND c.node_id=a.node_id
JOIN eghil_runtime_hpke_recipient_keys k
  ON k.authority_key=a.authority_key AND k.node_id=a.node_id
WHERE BIN_TO_UUID(a.attestation_id)=?
  AND BIN_TO_UUID(a.challenge_id)=?
  AND EXISTS (SELECT 1 FROM eghil_runtime_fleet_attestation_challenges ch
      WHERE ch.authority_key=a.authority_key AND ch.node_id=a.node_id
        AND ch.challenge_id=a.challenge_id AND ch.consumed_at IS NOT NULL)
  AND a.host_identity_sha256=? AND i.host_identity_sha256=?
  AND c.certificate_sha256=? AND c.host_identity_sha256=?
  AND c.status='active' AND c.not_before<=UTC_TIMESTAMP(6) AND c.not_after>UTC_TIMESTAMP(6)
  AND k.recipient_key_id=? AND k.public_key_sha256=?
  AND k.status='active' AND k.not_before<=UTC_TIMESTAMP(6) AND k.not_after>UTC_TIMESTAMP(6)
  AND p.policy_epoch=? AND a.policy_epoch=p.policy_epoch
  AND a.trust_root_sha256=p.trust_root_sha256
  AND a.host_identity_epoch=i.identity_epoch
  AND a.provider_statement_sha256 IS NOT NULL
  AND a.provider_signed_statement IS NOT NULL
  AND a.provider_signature_envelope_json IS NOT NULL
  AND a.evidence_sha256 IS NOT NULL AND a.evidence_verifier_id IS NOT NULL
  AND a.expires_at>UTC_TIMESTAMP(6)
  AND a.issued_at<=DATE_ADD(UTC_TIMESTAMP(6),INTERVAL (p.clock_skew_allowance_ms * 1000) MICROSECOND)
  AND a.issued_at>=DATE_SUB(UTC_TIMESTAMP(6),INTERVAL ((p.max_attestation_age_ms+p.clock_skew_allowance_ms) * 1000) MICROSECOND)
  AND (NOT p.require_hardware_backed OR a.hardware_backed)
  AND (p.required_runtime_measurement_sha256 IS NULL OR p.required_runtime_measurement_sha256=a.runtime_measurement_sha256)
  AND JSON_CONTAINS(p.allowed_identity_issuers,JSON_QUOTE(a.host_identity_issuer))=1
  AND a.attestation_id=(SELECT latest.attestation_id FROM eghil_runtime_fleet_host_attestations latest
      WHERE latest.authority_key=a.authority_key AND latest.node_id=a.node_id
      ORDER BY latest.verified_at DESC LIMIT 1 FOR SHARE)
  AND f.legacy_bridge_sealed=TRUE AND f.inventory_complete=TRUE
  AND m.status='serving' AND m.node_incarnation_id=a.node_incarnation_id
  AND m.protocol_version>=GREATEST(p.minimum_protocol_version,f.minimum_protocol_version)
  AND (SELECT COUNT(*) FROM eghil_runtime_fleet_member_events me
       WHERE me.authority_key=m.authority_key AND me.node_id=m.node_id)=m.membership_epoch
  AND EXISTS (SELECT 1 FROM eghil_runtime_fleet_member_events me
       WHERE me.authority_key=m.authority_key AND me.node_id=m.node_id
         AND me.node_membership_epoch=m.membership_epoch AND me.status=m.status
         AND me.node_incarnation_id=m.node_incarnation_id)
  AND h.status='active' AND h.pending_activation_id IS NULL
  AND h.active_generation=? AND h.fencing_epoch=?
  AND EXISTS (SELECT 1 FROM eghil_runtime_activation_events ae
       WHERE ae.authority_key=h.authority_key AND ae.activation_id=h.active_activation_id
         AND ae.event_type='activated' AND ae.event_sequence=h.event_sequence
         AND ae.fencing_epoch=h.fencing_epoch AND ae.target_generation=h.active_generation
         AND ae.target_sha256=h.active_sha256)
  AND n.node_incarnation_id=a.node_incarnation_id AND n.activation_id=h.active_activation_id
  AND n.generation=h.active_generation AND n.fencing_epoch=h.fencing_epoch AND n.status='serving'
  AND n.authority_event_sequence=h.event_sequence AND n.manifest_sha256=h.active_sha256
  AND n.state_sequence=(SELECT MAX(ne.state_sequence) FROM eghil_runtime_serving_node_events ne
       WHERE ne.authority_key=n.authority_key AND ne.node_id=n.node_id)
  AND EXISTS (SELECT 1 FROM eghil_runtime_serving_node_events ne
       WHERE ne.authority_key=n.authority_key AND ne.node_id=n.node_id
         AND ne.state_sequence=n.state_sequence AND ne.status='serving'
         AND ne.node_incarnation_id=n.node_incarnation_id AND ne.activation_id=n.activation_id
         AND ne.generation=n.generation AND ne.fencing_epoch=n.fencing_epoch
         AND ne.authority_event_sequence=n.authority_event_sequence AND ne.manifest_sha256=n.manifest_sha256)
  AND l.node_incarnation_id=n.node_incarnation_id AND l.activation_id=n.activation_id
  AND l.generation=n.generation AND l.fencing_epoch=n.fencing_epoch
  AND l.authority_event_sequence=n.authority_event_sequence AND l.manifest_sha256=n.manifest_sha256
  AND l.lease_expires_at>UTC_TIMESTAMP(6)
  AND TIMESTAMPADD(SECOND, ?, '1970-01-01 00:00:00')<=DATE_ADD(UTC_TIMESTAMP(6),INTERVAL 5 SECOND)
  AND TIMESTAMPADD(SECOND, ?, '1970-01-01 00:00:00')>UTC_TIMESTAMP(6)
  AND TIMESTAMPDIFF(MICROSECOND,TIMESTAMPADD(SECOND, ?, '1970-01-01 00:00:00'),TIMESTAMPADD(SECOND, ?, '1970-01-01 00:00:00'))<=300000000
FOR SHARE
"#;

#[derive(Clone)]
pub struct MySqlHpkeKeyAgentStore {
    issuer_pool: MySqlPool,
    agent_pool: MySqlPool,
}

impl MySqlHpkeKeyAgentStore {
    pub fn new(issuer_pool: MySqlPool, agent_pool: MySqlPool) -> Self {
        Self {
            issuer_pool,
            agent_pool,
        }
    }

    async fn require_database_role(
        tx: &mut Transaction<'_, MySql>,
        expected: &str,
    ) -> Result<(), KeyAgentServiceError> {
        let role: String = sqlx::query_scalar("SELECT SUBSTRING_INDEX(CURRENT_USER(), '@', 1)")
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        if role != expected {
            return Err(KeyAgentServiceError::ReplayOrFenceRejected);
        }
        Ok(())
    }

    fn claims_digest(
        claims: &ArtifactReleaseCapabilityClaimsV1,
    ) -> Result<String, KeyAgentServiceError> {
        let canonical =
            serde_json::to_vec(claims).map_err(|_| KeyAgentServiceError::CapabilityRejected)?;
        Ok(hex_sha256(&canonical))
    }

    fn positive_i64(value: u64) -> Result<i64, KeyAgentServiceError> {
        i64::try_from(value)
            .ok()
            .filter(|v| *v > 0)
            .ok_or(KeyAgentServiceError::BindingRejected)
    }

    /// Reconcile a possibly committed grant using the stable KF20 challenge
    /// as the idempotency key. The exact original claims are stored with the
    /// grant, so a restarted issuer can re-sign them even when it regenerated
    /// a different per-attempt jti/grant_id/issued_at/expiry.
    async fn reconcile_issued_grant(
        &self,
        claims: &ArtifactReleaseCapabilityClaimsV1,
        challenge_id: Uuid,
    ) -> Result<ArtifactReleaseCapabilityClaimsV1, KeyAgentServiceError> {
        let mut tx = self
            .issuer_pool
            .begin()
            .await
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        Self::require_database_role(&mut tx, "eghil_trust_verifier").await?;
        // Validate current state before reading the grant. The issuer role is
        // intentionally SELECT/INSERT-only for grants; reconciliation does
        // not request key-agent consumption privileges.
        Self::validate_current_binding(&mut tx, claims).await?;
        let row = sqlx::query(
            "SELECT jti,grant_id,claims_sha256,claims_canonical_json,consumed_at,expires_at,expires_at>UTC_TIMESTAMP(6) AS live FROM eghil_runtime_hpke_key_agent_grants WHERE challenge_id=UUID_TO_BIN(?)"
        )
            .bind(challenge_id.to_string())
            .fetch_optional(&mut *tx).await
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?
            .ok_or(KeyAgentServiceError::ReplayOrFenceRejected)?;
        let stored_jti: String = row
            .try_get("jti")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        let stored_grant_id: String = row
            .try_get("grant_id")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        let stored_digest: String = row
            .try_get("claims_sha256")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        let stored_bytes: Option<Vec<u8>> = row
            .try_get("claims_canonical_json")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        let consumed_at: Option<time::OffsetDateTime> = row
            .try_get("consumed_at")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        let expires_at: time::OffsetDateTime = row
            .try_get("expires_at")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        let live: bool = row
            .try_get("live")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        if consumed_at.is_some() || !live {
            return Err(KeyAgentServiceError::ReplayOrFenceRejected);
        }
        let resolved = match stored_bytes {
            Some(bytes) => {
                let persisted: ArtifactReleaseCapabilityClaimsV1 =
                    serde_json::from_slice(&bytes)
                        .map_err(|_| KeyAgentServiceError::CapabilityRejected)?;
                let canonical = serde_json::to_vec(&persisted)
                    .map_err(|_| KeyAgentServiceError::CapabilityRejected)?;
                if canonical != bytes
                    || hex_sha256(&bytes) != stored_digest
                    || !persisted.same_issuance_intent(claims)
                    || stored_jti != persisted.jti
                    || stored_grant_id != persisted.grant_id
                    || expires_at.unix_timestamp()
                        != i64::try_from(persisted.expires_at_unix_seconds)
                            .map_err(|_| KeyAgentServiceError::BindingRejected)?
                {
                    return Err(KeyAgentServiceError::ReplayOrFenceRejected);
                }
                persisted
            }
            // Rows created before claim snapshots support only exact retries.
            None => {
                if stored_digest != Self::claims_digest(claims)?
                    || stored_jti != claims.jti
                    || stored_grant_id != claims.grant_id
                    || expires_at.unix_timestamp()
                        != i64::try_from(claims.expires_at_unix_seconds)
                            .map_err(|_| KeyAgentServiceError::BindingRejected)?
                {
                    return Err(KeyAgentServiceError::ReplayOrFenceRejected);
                }
                claims.clone()
            }
        };
        tx.commit()
            .await
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        Ok(resolved)
    }

    async fn validate_fleet_integrity(
        tx: &mut Transaction<'_, MySql>,
        authority_key: &str,
    ) -> Result<(), KeyAgentServiceError> {
        let head = sqlx::query(
            "SELECT membership_epoch,minimum_protocol_version,legacy_bridge_sealed,inventory_sha256,inventory_complete FROM eghil_runtime_fleet_heads WHERE authority_key=? FOR SHARE"
        ).bind(authority_key).fetch_optional(&mut **tx).await
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?
            .ok_or(KeyAgentServiceError::ReplayOrFenceRejected)?;
        let epoch: i64 = head
            .try_get("membership_epoch")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        let _minimum_protocol: i32 = head
            .try_get("minimum_protocol_version")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        let sealed: bool = head
            .try_get("legacy_bridge_sealed")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        let stored_digest: Option<String> = head
            .try_get("inventory_sha256")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        let inventory_complete: bool = head
            .try_get("inventory_complete")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        let expected_events = epoch
            .checked_sub(1)
            .filter(|v| *v >= 0)
            .ok_or(KeyAgentServiceError::ReplayOrFenceRejected)?;
        let (event_count, distinct_count, first_epoch, last_epoch): (u64,u64,Option<i64>,Option<i64>) = sqlx::query_as(
            "SELECT COUNT(*),COUNT(DISTINCT fleet_epoch),MIN(fleet_epoch),MAX(fleet_epoch) FROM (SELECT fleet_epoch FROM eghil_runtime_fleet_member_events WHERE authority_key=? UNION ALL SELECT fleet_epoch FROM eghil_runtime_fleet_head_events WHERE authority_key=?) AS kf19_events"
        ).bind(authority_key).bind(authority_key).fetch_one(&mut **tx).await.map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        if event_count
            != u64::try_from(expected_events)
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?
            || distinct_count != event_count
            || (event_count == 0 && (first_epoch.is_some() || last_epoch.is_some()))
            || (event_count > 0 && (first_epoch != Some(2) || last_epoch != Some(epoch)))
        {
            return Err(KeyAgentServiceError::ReplayOrFenceRejected);
        }
        let rows = sqlx::query(
            "SELECT authority_key,node_id,status,membership_epoch,node_incarnation_id,protocol_version,capabilities_sha256,failure_code FROM eghil_runtime_fleet_members WHERE authority_key=? ORDER BY node_id FOR SHARE"
        ).bind(authority_key).fetch_all(&mut **tx).await.map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        if rows.is_empty() {
            return Err(KeyAgentServiceError::ReplayOrFenceRejected);
        }
        let mut members = Vec::with_capacity(rows.len());
        for row in &rows {
            let status_text: String = row
                .try_get("status")
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
            let status = match status_text.as_str() {
                "expected" => RuntimeFleetMemberStatus::Expected,
                "enrolled" => RuntimeFleetMemberStatus::Enrolled,
                "serving" => RuntimeFleetMemberStatus::Serving,
                "draining" => RuntimeFleetMemberStatus::Draining,
                "drained" => RuntimeFleetMemberStatus::Drained,
                "retired" => RuntimeFleetMemberStatus::Retired,
                "quarantined" => RuntimeFleetMemberStatus::Quarantined,
                _ => return Err(KeyAgentServiceError::ReplayOrFenceRejected),
            };
            let member = RuntimeFleetMemberRecord {
                authority_key: row
                    .try_get("authority_key")
                    .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?,
                node_id: row
                    .try_get("node_id")
                    .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?,
                status,
                membership_epoch: u64::try_from(
                    row.try_get::<i64, _>("membership_epoch")
                        .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?,
                )
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?,
                node_incarnation_id: row
                    .try_get("node_incarnation_id")
                    .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?,
                protocol_version: u32::try_from(
                    row.try_get::<i32, _>("protocol_version")
                        .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?,
                )
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?,
                capabilities_sha256: row
                    .try_get("capabilities_sha256")
                    .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?,
                failure_code: row
                    .try_get("failure_code")
                    .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?,
            };
            if member.membership_epoch == 0 {
                return Err(KeyAgentServiceError::ReplayOrFenceRejected);
            }
            let (count, first, last): (u64,Option<i64>,Option<i64>) = sqlx::query_as(
                "SELECT COUNT(*),MIN(node_membership_epoch),MAX(node_membership_epoch) FROM eghil_runtime_fleet_member_events WHERE authority_key=? AND node_id=?"
            ).bind(authority_key).bind(&member.node_id).fetch_one(&mut **tx).await.map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
            let node_epoch = i64::try_from(member.membership_epoch)
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
            if count != member.membership_epoch || first != Some(1) || last != Some(node_epoch) {
                return Err(KeyAgentServiceError::ReplayOrFenceRejected);
            }
            let latest = sqlx::query(
                "SELECT status,node_incarnation_id,protocol_version,capabilities_sha256,failure_code FROM eghil_runtime_fleet_member_events WHERE authority_key=? AND node_id=? AND node_membership_epoch=?"
            ).bind(authority_key).bind(&member.node_id).bind(node_epoch).fetch_optional(&mut **tx).await
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?
                .ok_or(KeyAgentServiceError::ReplayOrFenceRejected)?;
            let latest_status: String = latest
                .try_get("status")
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
            let latest_incarnation: Option<Uuid> = latest
                .try_get("node_incarnation_id")
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
            let latest_protocol: i32 = latest
                .try_get("protocol_version")
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
            let latest_capabilities: Option<String> = latest
                .try_get("capabilities_sha256")
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
            let latest_failure: Option<String> = latest
                .try_get("failure_code")
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
            if latest_status != member.status.as_str()
                || latest_incarnation != member.node_incarnation_id
                || u32::try_from(latest_protocol).ok() != Some(member.protocol_version)
                || latest_capabilities != member.capabilities_sha256
                || latest_failure != member.failure_code
            {
                return Err(KeyAgentServiceError::ReplayOrFenceRejected);
            }
            members.push(member);
        }
        let computed = fleet_inventory_sha256(&members)
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        if !sealed || !inventory_complete || stored_digest.as_deref() != Some(computed.as_str()) {
            return Err(KeyAgentServiceError::ReplayOrFenceRejected);
        }
        let head_event = sqlx::query(
            "SELECT event_kind,inventory_sha256 FROM eghil_runtime_fleet_head_events WHERE authority_key=? AND fleet_epoch=?"
        ).bind(authority_key).bind(epoch).fetch_optional(&mut **tx).await
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?
            .ok_or(KeyAgentServiceError::ReplayOrFenceRejected)?;
        let kind: String = head_event
            .try_get("event_kind")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        let event_digest: String = head_event
            .try_get("inventory_sha256")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        if !matches!(kind.as_str(), "legacy_bridge_sealed" | "inventory_attested")
            || event_digest != computed
        {
            return Err(KeyAgentServiceError::ReplayOrFenceRejected);
        }
        Ok(())
    }

    async fn lock_current_identity(
        tx: &mut Transaction<'_, MySql>,
        claims: &ArtifactReleaseCapabilityClaimsV1,
    ) -> Result<(), KeyAgentServiceError> {
        let locked = sqlx::query_scalar::<_, String>(
            "SELECT i.authority_key FROM eghil_runtime_fleet_expected_host_identities i \
             WHERE EXISTS (SELECT 1 FROM eghil_runtime_fleet_host_attestations a \
               WHERE BIN_TO_UUID(a.attestation_id)=? AND a.authority_key=i.authority_key \
                 AND a.node_id=i.node_id AND a.host_identity_sha256=?) \
             FOR UPDATE OF i",
        )
        .bind(&claims.evidence_receipt_id)
        .bind(&claims.host_identity_sha256)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        if locked.is_none() {
            return Err(KeyAgentServiceError::ReplayOrFenceRejected);
        }
        Ok(())
    }

    async fn validate_current_binding(
        tx: &mut Transaction<'_, MySql>,
        claims: &ArtifactReleaseCapabilityClaimsV1,
    ) -> Result<(Uuid, String, String), KeyAgentServiceError> {
        if claims.evidence_receipt_id.len() != 36
            || claims.host_identity_sha256.len() != 64
            || claims.client_certificate_sha256.len() != 64
            || claims.recipient_public_key_sha256.len() != 64
        {
            return Err(KeyAgentServiceError::BindingRejected);
        }
        let issued = i64::try_from(claims.issued_at_unix_seconds)
            .map_err(|_| KeyAgentServiceError::BindingRejected)?;
        let expires = i64::try_from(claims.expires_at_unix_seconds)
            .map_err(|_| KeyAgentServiceError::BindingRejected)?;
        // Lock only the parent identity row exclusively. The following
        // CURRENT_BINDING_SQL uses FOR SHARE over the read-only snapshot.
        Self::lock_current_identity(tx, claims).await?;
        let row = sqlx::query(CURRENT_BINDING_SQL)
            .bind(&claims.evidence_receipt_id)
            .bind(&claims.challenge_id)
            .bind(&claims.host_identity_sha256)
            .bind(&claims.host_identity_sha256)
            .bind(&claims.client_certificate_sha256)
            .bind(&claims.host_identity_sha256)
            .bind(&claims.recipient_key_id)
            .bind(&claims.recipient_public_key_sha256)
            .bind(Self::positive_i64(claims.policy_epoch)?)
            .bind(Self::positive_i64(claims.runtime_generation)?)
            .bind(Self::positive_i64(claims.fencing_token)?)
            .bind(issued)
            .bind(expires)
            .bind(issued)
            .bind(expires)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?
            .ok_or(KeyAgentServiceError::ReplayOrFenceRejected)?;
        let attestation_id: Uuid = row
            .try_get("attestation_id")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        let authority_key: String = row
            .try_get("authority_key")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        let node_id: String = row
            .try_get("node_id")
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
        Self::validate_fleet_integrity(tx, &authority_key).await?;
        Ok((attestation_id, authority_key, node_id))
    }

    async fn insert_audit_event_tx(
        tx: &mut Transaction<'_, MySql>,
        event: &KeyAgentAuditEvent,
    ) -> Result<(), KeyAgentServiceError> {
        let outcome = match event.outcome {
            KeyAgentAuditOutcome::AuthorizationConsumed => "authorization_consumed",
            KeyAgentAuditOutcome::DecryptionSucceeded => "decryption_succeeded",
            KeyAgentAuditOutcome::DecryptionRejected => "decryption_rejected",
        };
        let attestation_id = Uuid::parse_str(&event.evidence_receipt_id)
            .map_err(|_| KeyAgentServiceError::AuditUnavailable)?;
        let challenge_id = Uuid::parse_str(&event.challenge_id)
            .map_err(|_| KeyAgentServiceError::AuditUnavailable)?;
        let result = sqlx::query(
            "INSERT INTO eghil_runtime_hpke_key_agent_audit (event_id,outcome,jti,grant_id,challenge_id,attestation_id,authority_key,node_id,host_identity_sha256,client_certificate_sha256,tenant_id,artifact_id,release_id,recipient_key_id,recipient_public_key_sha256,envelope_sha256,aad_sha256,runtime_generation,fencing_token,policy_epoch) SELECT ?,?,?,?,UUID_TO_BIN(?),?,g.authority_key,g.node_id,?,?,?,?,?,?,?,?,?,?,?,? FROM eghil_runtime_hpke_key_agent_grants g WHERE g.jti=? AND g.grant_id=? AND g.challenge_id=UUID_TO_BIN(?) AND g.attestation_id=? AND g.host_identity_sha256=? AND g.client_certificate_sha256=? AND g.tenant_id=? AND g.artifact_id=? AND g.release_id=? AND g.recipient_key_id=? AND g.recipient_public_key_sha256=? AND g.envelope_sha256=? AND g.aad_sha256=? AND g.runtime_generation=? AND g.fencing_token=? AND g.policy_epoch=? AND g.consumed_at IS NOT NULL"
        )
            .bind(Uuid::new_v4()).bind(outcome).bind(&event.jti).bind(&event.grant_id)
            .bind(&event.challenge_id).bind(attestation_id).bind(&event.host_identity_sha256)
            .bind(&event.client_certificate_sha256).bind(&event.tenant_id).bind(&event.artifact_id)
            .bind(&event.release_id).bind(&event.recipient_key_id)
            .bind(&event.recipient_public_key_sha256).bind(&event.envelope_sha256).bind(&event.aad_sha256)
            .bind(Self::positive_i64(event.runtime_generation).map_err(|_| KeyAgentServiceError::AuditUnavailable)?)
            .bind(Self::positive_i64(event.fencing_token).map_err(|_| KeyAgentServiceError::AuditUnavailable)?)
            .bind(Self::positive_i64(event.policy_epoch).map_err(|_| KeyAgentServiceError::AuditUnavailable)?)
            .bind(&event.jti).bind(&event.grant_id).bind(challenge_id.to_string()).bind(attestation_id)
            .bind(&event.host_identity_sha256).bind(&event.client_certificate_sha256)
            .bind(&event.tenant_id).bind(&event.artifact_id).bind(&event.release_id).bind(&event.recipient_key_id)
            .bind(&event.recipient_public_key_sha256).bind(&event.envelope_sha256).bind(&event.aad_sha256)
            .bind(Self::positive_i64(event.runtime_generation).map_err(|_| KeyAgentServiceError::AuditUnavailable)?)
            .bind(Self::positive_i64(event.fencing_token).map_err(|_| KeyAgentServiceError::AuditUnavailable)?)
            .bind(Self::positive_i64(event.policy_epoch).map_err(|_| KeyAgentServiceError::AuditUnavailable)?)
            .execute(&mut **tx).await.map_err(|_| KeyAgentServiceError::AuditUnavailable)?;
        if result.rows_affected() != 1 {
            return Err(KeyAgentServiceError::AuditUnavailable);
        }
        Ok(())
    }
}

impl ArtifactKeyAgentGrantRegistrar for MySqlHpkeKeyAgentStore {
    fn register_issued_grant<'a>(
        &'a self,
        claims: &'a ArtifactReleaseCapabilityClaimsV1,
    ) -> BoxFuture<'a, Result<ArtifactReleaseCapabilityClaimsV1, KeyAgentServiceError>> {
        Box::pin(async move {
            let challenge_id = Uuid::parse_str(&claims.challenge_id)
                .map_err(|_| KeyAgentServiceError::BindingRejected)?;
            let canonical_claims =
                serde_json::to_vec(claims).map_err(|_| KeyAgentServiceError::CapabilityRejected)?;
            let digest = hex_sha256(&canonical_claims);
            let mut tx = self
                .issuer_pool
                .begin()
                .await
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
            Self::require_database_role(&mut tx, "eghil_trust_verifier").await?;
            let (attestation_id, authority_key, node_id) =
                Self::validate_current_binding(&mut tx, claims).await?;
            let result = sqlx::query(
                "INSERT INTO eghil_runtime_hpke_key_agent_grants (jti,grant_id,challenge_id,authority_key,node_id,attestation_id,claims_sha256,host_identity_sha256,client_certificate_sha256,tenant_id,artifact_id,release_id,recipient_key_id,recipient_public_key_sha256,envelope_sha256,aad_sha256,runtime_generation,fencing_token,policy_epoch,issued_at,expires_at,claims_canonical_json) VALUES (?,?,UUID_TO_BIN(?),?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,TIMESTAMPADD(SECOND, ?, '1970-01-01 00:00:00'),TIMESTAMPADD(SECOND, ?, '1970-01-01 00:00:00'),?)"
            )
                .bind(&claims.jti).bind(&claims.grant_id).bind(challenge_id.to_string())
                .bind(&authority_key).bind(&node_id).bind(attestation_id).bind(&digest)
                .bind(&claims.host_identity_sha256).bind(&claims.client_certificate_sha256)
                .bind(&claims.tenant_id).bind(&claims.artifact_id).bind(&claims.release_id)
                .bind(&claims.recipient_key_id).bind(&claims.recipient_public_key_sha256)
                .bind(&claims.envelope_sha256).bind(&claims.aad_sha256)
                .bind(Self::positive_i64(claims.runtime_generation)?).bind(Self::positive_i64(claims.fencing_token)?)
                .bind(Self::positive_i64(claims.policy_epoch)?)
                .bind(i64::try_from(claims.issued_at_unix_seconds).map_err(|_| KeyAgentServiceError::BindingRejected)?)
                .bind(i64::try_from(claims.expires_at_unix_seconds).map_err(|_| KeyAgentServiceError::BindingRejected)?)
                .bind(&canonical_claims)
                .execute(&mut *tx).await;
            let inserted = matches!(result, Ok(ref result) if result.rows_affected() == 1);
            if !inserted {
                let _ = tx.rollback().await;
                return self.reconcile_issued_grant(claims, challenge_id).await;
            }
            match tx.commit().await {
                Ok(()) => Ok(claims.clone()),
                Err(_) => self.reconcile_issued_grant(claims, challenge_id).await,
            }
        })
    }
}

impl ArtifactKeyAgentReplayLedger for MySqlHpkeKeyAgentStore {
    fn consume_once<'a>(
        &'a self,
        peer: &'a KeyAgentPeerScope,
        claims: &'a ArtifactReleaseCapabilityClaimsV1,
    ) -> BoxFuture<'a, Result<(), KeyAgentServiceError>> {
        Box::pin(async move {
            if peer.host_identity_sha256() != claims.host_identity_sha256
                || peer.client_certificate_sha256() != claims.client_certificate_sha256
            {
                return Err(KeyAgentServiceError::BindingRejected);
            }
            let challenge_id = Uuid::parse_str(&claims.challenge_id)
                .map_err(|_| KeyAgentServiceError::BindingRejected)?;
            let digest = Self::claims_digest(claims)?;
            let mut tx = self
                .agent_pool
                .begin()
                .await
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
            Self::require_database_role(&mut tx, "eghil_key_agent").await?;
            let (attestation_id, authority_key, node_id) =
                Self::validate_current_binding(&mut tx, claims).await?;
            if peer.authority_key() != authority_key || peer.node_id() != node_id {
                return Err(KeyAgentServiceError::BindingRejected);
            }
            let grant = sqlx::query(
                "SELECT claims_sha256,consumed_at,expires_at>UTC_TIMESTAMP(6) AS live FROM eghil_runtime_hpke_key_agent_grants WHERE jti=? AND grant_id=? AND challenge_id=UUID_TO_BIN(?) AND attestation_id=? FOR UPDATE"
            ).bind(&claims.jti).bind(&claims.grant_id).bind(challenge_id.to_string()).bind(attestation_id)
                .fetch_optional(&mut *tx).await.map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?
                .ok_or(KeyAgentServiceError::ReplayOrFenceRejected)?;
            let stored_digest: String = grant
                .try_get("claims_sha256")
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
            let consumed_at: Option<time::OffsetDateTime> = grant
                .try_get("consumed_at")
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
            let live: bool = grant
                .try_get("live")
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
            if stored_digest != digest || consumed_at.is_some() || !live {
                return Err(KeyAgentServiceError::ReplayOrFenceRejected);
            }
            let update = sqlx::query("UPDATE eghil_runtime_hpke_key_agent_grants SET consumed_at=UTC_TIMESTAMP(6) WHERE jti=? AND consumed_at IS NULL AND expires_at>UTC_TIMESTAMP(6)")
                .bind(&claims.jti).execute(&mut *tx).await.map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?;
            if update.rows_affected() != 1 {
                return Err(KeyAgentServiceError::ReplayOrFenceRejected);
            }
            // Consumption and its authorization audit are one atomic commit.
            Self::insert_audit_event_tx(&mut tx, &authorization_consumed_event(claims))
                .await
                .map_err(|_| KeyAgentServiceError::AuditUnavailable)?;
            tx.commit()
                .await
                .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)
        })
    }
}

impl ArtifactKeyAgentAudit for MySqlHpkeKeyAgentStore {
    fn record<'a>(
        &'a self,
        event: KeyAgentAuditEvent,
    ) -> BoxFuture<'a, Result<(), KeyAgentServiceError>> {
        Box::pin(async move {
            if event.outcome == KeyAgentAuditOutcome::AuthorizationConsumed {
                return Err(KeyAgentServiceError::AuditUnavailable);
            }
            let outcome = match event.outcome {
                KeyAgentAuditOutcome::AuthorizationConsumed => "authorization_consumed",
                KeyAgentAuditOutcome::DecryptionSucceeded => "decryption_succeeded",
                KeyAgentAuditOutcome::DecryptionRejected => "decryption_rejected",
            };
            let attestation_id = Uuid::parse_str(&event.evidence_receipt_id)
                .map_err(|_| KeyAgentServiceError::AuditUnavailable)?;
            let challenge_id = Uuid::parse_str(&event.challenge_id)
                .map_err(|_| KeyAgentServiceError::AuditUnavailable)?;
            let mut tx = self
                .agent_pool
                .begin()
                .await
                .map_err(|_| KeyAgentServiceError::AuditUnavailable)?;
            Self::require_database_role(&mut tx, "eghil_key_agent")
                .await
                .map_err(|_| KeyAgentServiceError::AuditUnavailable)?;
            let result = sqlx::query(
                "INSERT INTO eghil_runtime_hpke_key_agent_audit (event_id,outcome,jti,grant_id,challenge_id,attestation_id,authority_key,node_id,host_identity_sha256,client_certificate_sha256,tenant_id,artifact_id,release_id,recipient_key_id,recipient_public_key_sha256,envelope_sha256,aad_sha256,runtime_generation,fencing_token,policy_epoch) SELECT ?,?,?,?,UUID_TO_BIN(?),?,g.authority_key,g.node_id,?,?,?,?,?,?,?,?,?,?,?,? FROM eghil_runtime_hpke_key_agent_grants g WHERE g.jti=? AND g.grant_id=? AND g.challenge_id=UUID_TO_BIN(?) AND g.attestation_id=? AND g.host_identity_sha256=? AND g.client_certificate_sha256=? AND g.tenant_id=? AND g.artifact_id=? AND g.release_id=? AND g.recipient_key_id=? AND g.recipient_public_key_sha256=? AND g.envelope_sha256=? AND g.aad_sha256=? AND g.runtime_generation=? AND g.fencing_token=? AND g.policy_epoch=? AND g.consumed_at IS NOT NULL"
            )
                .bind(Uuid::new_v4()).bind(outcome).bind(&event.jti).bind(&event.grant_id).bind(&event.challenge_id)
                .bind(attestation_id).bind(&event.host_identity_sha256).bind(&event.client_certificate_sha256)
                .bind(&event.tenant_id).bind(&event.artifact_id).bind(&event.release_id).bind(&event.recipient_key_id)
                .bind(&event.recipient_public_key_sha256).bind(&event.envelope_sha256).bind(&event.aad_sha256)
                .bind(Self::positive_i64(event.runtime_generation).map_err(|_| KeyAgentServiceError::AuditUnavailable)?)
                .bind(Self::positive_i64(event.fencing_token).map_err(|_| KeyAgentServiceError::AuditUnavailable)?)
                .bind(Self::positive_i64(event.policy_epoch).map_err(|_| KeyAgentServiceError::AuditUnavailable)?)
                .bind(&event.jti).bind(&event.grant_id).bind(challenge_id.to_string()).bind(attestation_id)
                .bind(&event.host_identity_sha256).bind(&event.client_certificate_sha256)
                .bind(&event.tenant_id).bind(&event.artifact_id).bind(&event.release_id).bind(&event.recipient_key_id)
                .bind(&event.recipient_public_key_sha256).bind(&event.envelope_sha256).bind(&event.aad_sha256)
                .bind(Self::positive_i64(event.runtime_generation).map_err(|_| KeyAgentServiceError::AuditUnavailable)?)
                .bind(Self::positive_i64(event.fencing_token).map_err(|_| KeyAgentServiceError::AuditUnavailable)?)
                .bind(Self::positive_i64(event.policy_epoch).map_err(|_| KeyAgentServiceError::AuditUnavailable)?)
                .execute(&mut *tx).await.map_err(|_| KeyAgentServiceError::AuditUnavailable)?;
            if result.rows_affected() != 1 {
                return Err(KeyAgentServiceError::AuditUnavailable);
            }
            tx.commit()
                .await
                .map_err(|_| KeyAgentServiceError::AuditUnavailable)?;
            Ok(())
        })
    }

    fn record_success_if_current<'a>(
        &'a self,
        claims: &'a ArtifactReleaseCapabilityClaimsV1,
        event: KeyAgentAuditEvent,
    ) -> BoxFuture<'a, Result<(), KeyAgentServiceError>> {
        Box::pin(async move {
            if event.outcome != KeyAgentAuditOutcome::DecryptionSucceeded {
                return Err(KeyAgentServiceError::AuditUnavailable);
            }
            let mut tx = self
                .agent_pool
                .begin()
                .await
                .map_err(|_| KeyAgentServiceError::AuditUnavailable)?;
            Self::require_database_role(&mut tx, "eghil_key_agent")
                .await
                .map_err(|_| KeyAgentServiceError::AuditUnavailable)?;
            // `validate_current_binding` locks the KF20 expected-host parent row
            // and checks active mTLS certificate, recipient key, policy epoch,
            // serving generation and fence in this same transaction. Lifecycle
            // changes lock that same parent row, establishing a release/revoke
            // linearization point.
            Self::validate_current_binding(&mut tx, claims)
                .await
                .map_err(|_| KeyAgentServiceError::BindingRejected)?;
            Self::insert_audit_event_tx(&mut tx, &event).await?;
            tx.commit()
                .await
                .map_err(|_| KeyAgentServiceError::AuditUnavailable)?;
            Ok(())
        })
    }
}

fn authorization_consumed_event(claims: &ArtifactReleaseCapabilityClaimsV1) -> KeyAgentAuditEvent {
    KeyAgentAuditEvent {
        outcome: KeyAgentAuditOutcome::AuthorizationConsumed,
        jti: claims.jti.clone(),
        grant_id: claims.grant_id.clone(),
        challenge_id: claims.challenge_id.clone(),
        host_identity_sha256: claims.host_identity_sha256.clone(),
        client_certificate_sha256: claims.client_certificate_sha256.clone(),
        evidence_receipt_id: claims.evidence_receipt_id.clone(),
        tenant_id: claims.tenant_id.clone(),
        artifact_id: claims.artifact_id.clone(),
        release_id: claims.release_id.clone(),
        recipient_key_id: claims.recipient_key_id.clone(),
        recipient_public_key_sha256: claims.recipient_public_key_sha256.clone(),
        envelope_sha256: claims.envelope_sha256.clone(),
        aad_sha256: claims.aad_sha256.clone(),
        runtime_generation: claims.runtime_generation,
        fencing_token: claims.fencing_token,
        policy_epoch: claims.policy_epoch,
    }
}

fn hex_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    output
}

impl MySqlHpkeKeyAgentStore {
    fn lifecycle_command_digest(
        command: &HpkeKeyLifecycleCommand,
    ) -> Result<String, KeyAgentServiceError> {
        let bytes = serde_json::to_vec(command)
            .map_err(|_| KeyAgentServiceError::InvalidLifecycleCommand)?;
        Ok(hex_sha256(&bytes))
    }

    fn lifecycle_timestamp(seconds: u64) -> Result<time::OffsetDateTime, KeyAgentServiceError> {
        let seconds =
            i64::try_from(seconds).map_err(|_| KeyAgentServiceError::InvalidLifecycleCommand)?;
        time::OffsetDateTime::from_unix_timestamp(seconds)
            .map_err(|_| KeyAgentServiceError::InvalidLifecycleCommand)
    }

    fn lifecycle_action(value: &str) -> Result<&'static str, KeyAgentServiceError> {
        match value {
            "enrolled" => Ok("enrolled"),
            "rotated" => Ok("rotated"),
            "revoked" => Ok("revoked"),
            _ => Err(KeyAgentServiceError::LifecycleConflict),
        }
    }

    async fn find_lifecycle_receipt_tx(
        tx: &mut Transaction<'_, MySql>,
        command: &HpkeKeyLifecycleCommand,
        command_digest: &str,
    ) -> Result<Option<HpkeKeyLifecycleReceipt>, KeyAgentServiceError> {
        let row = sqlx::query(
            "SELECT event_id,correlation_id,command_sha256,credential_kind,action,credential_id,epoch \
             FROM eghil_runtime_hpke_key_lifecycle_events WHERE correlation_id=? FOR UPDATE"
        ).bind(command.correlation_id).fetch_optional(&mut **tx).await
            .map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let stored_digest: String = row
            .try_get("command_sha256")
            .map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
        if stored_digest != command_digest {
            return Err(KeyAgentServiceError::LifecycleConflict);
        }
        let kind: String = row
            .try_get("credential_kind")
            .map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
        let action: String = row
            .try_get("action")
            .map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
        let credential_id: String = row
            .try_get("credential_id")
            .map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
        let epoch: i64 = row
            .try_get("epoch")
            .map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
        let credential_kind = match kind.as_str() {
            "peer_certificate" => "peer_certificate",
            "recipient_key" => "recipient_key",
            _ => return Err(KeyAgentServiceError::LifecycleConflict),
        };
        Ok(Some(HpkeKeyLifecycleReceipt {
            event_id: row
                .try_get("event_id")
                .map_err(|_| KeyAgentServiceError::LifecycleConflict)?,
            correlation_id: row
                .try_get("correlation_id")
                .map_err(|_| KeyAgentServiceError::LifecycleConflict)?,
            credential_kind,
            action: Self::lifecycle_action(&action)?,
            credential_id,
            epoch: u64::try_from(epoch).map_err(|_| KeyAgentServiceError::LifecycleConflict)?,
        }))
    }

    async fn reconcile_lifecycle_receipt(
        &self,
        command: &HpkeKeyLifecycleCommand,
        command_digest: &str,
    ) -> Result<HpkeKeyLifecycleReceipt, KeyAgentServiceError> {
        let mut tx = self
            .issuer_pool
            .begin()
            .await
            .map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
        Self::require_database_role(&mut tx, "eghil_trust_verifier").await?;
        let receipt = Self::find_lifecycle_receipt_tx(&mut tx, command, command_digest)
            .await?
            .ok_or(KeyAgentServiceError::LifecycleConflict)?;
        tx.commit()
            .await
            .map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
        Ok(receipt)
    }

    async fn lock_lifecycle_identity(
        tx: &mut Transaction<'_, MySql>,
        command: &HpkeKeyLifecycleCommand,
    ) -> Result<String, KeyAgentServiceError> {
        sqlx::query_scalar::<_, String>(
            "SELECT host_identity_sha256 FROM eghil_runtime_fleet_expected_host_identities \
             WHERE authority_key=? AND node_id=? FOR UPDATE",
        )
        .bind(&command.authority_key)
        .bind(&command.node_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|_| KeyAgentServiceError::LifecycleConflict)?
        .ok_or(KeyAgentServiceError::LifecycleConflict)
    }

    async fn next_peer_certificate_epoch(
        tx: &mut Transaction<'_, MySql>,
        command: &HpkeKeyLifecycleCommand,
    ) -> Result<i64, KeyAgentServiceError> {
        sqlx::query_scalar(
            "SELECT COALESCE(MAX(certificate_epoch),0)+1 FROM eghil_runtime_hpke_peer_certificates WHERE authority_key=? AND node_id=?"
        ).bind(&command.authority_key).bind(&command.node_id).fetch_one(&mut **tx).await
            .map_err(|_| KeyAgentServiceError::LifecycleConflict)
    }

    async fn next_recipient_key_epoch(
        tx: &mut Transaction<'_, MySql>,
        command: &HpkeKeyLifecycleCommand,
    ) -> Result<i64, KeyAgentServiceError> {
        sqlx::query_scalar(
            "SELECT COALESCE(MAX(key_epoch),0)+1 FROM eghil_runtime_hpke_recipient_keys WHERE authority_key=? AND node_id=?"
        ).bind(&command.authority_key).bind(&command.node_id).fetch_one(&mut **tx).await
            .map_err(|_| KeyAgentServiceError::LifecycleConflict)
    }

    async fn append_lifecycle_event(
        tx: &mut Transaction<'_, MySql>,
        command: &HpkeKeyLifecycleCommand,
        command_digest: &str,
        event_id: Uuid,
        kind: &str,
        action: &str,
        credential_id: &str,
        previous_credential_id: Option<&str>,
        credential_sha256: &str,
        epoch: i64,
    ) -> Result<(), KeyAgentServiceError> {
        let result = sqlx::query(
            "INSERT INTO eghil_runtime_hpke_key_lifecycle_events \
             (event_id,correlation_id,command_sha256,authority_key,node_id,credential_kind,action,credential_id,previous_credential_id,credential_sha256,epoch,actor_id,reason_code) \
             VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?)"
        )
            .bind(event_id).bind(command.correlation_id).bind(command_digest)
            .bind(&command.authority_key).bind(&command.node_id).bind(kind).bind(action)
            .bind(credential_id).bind(previous_credential_id).bind(credential_sha256)
            .bind(epoch).bind(&command.actor_id).bind(&command.reason_code)
            .execute(&mut **tx).await.map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
        if result.rows_affected() != 1 {
            return Err(KeyAgentServiceError::LifecycleConflict);
        }
        Ok(())
    }
}

impl ArtifactHpkeKeyLifecycleAdmin for MySqlHpkeKeyAgentStore {
    fn apply<'a>(
        &'a self,
        command: &'a HpkeKeyLifecycleCommand,
    ) -> BoxFuture<'a, Result<HpkeKeyLifecycleReceipt, KeyAgentServiceError>> {
        Box::pin(async move {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| KeyAgentServiceError::ClockUnavailable)?
                .as_secs();
            validate_hpke_key_lifecycle_command(command, now)?;
            let command_digest = Self::lifecycle_command_digest(command)?;
            let mut tx = self
                .issuer_pool
                .begin()
                .await
                .map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
            Self::require_database_role(&mut tx, "eghil_trust_verifier").await?;
            // Lock the host identity before the first consistent read. In
            // MySQL REPEATABLE READ this ensures the read snapshot is created
            // after any concurrent lifecycle command that held this same lock.
            let current_host_identity = Self::lock_lifecycle_identity(&mut tx, command).await?;
            // Re-read after the parent-row lock so concurrent identical retries
            // converge even under MySQL REPEATABLE READ.
            if let Some(receipt) =
                Self::find_lifecycle_receipt_tx(&mut tx, command, &command_digest).await?
            {
                tx.commit()
                    .await
                    .map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
                return Ok(receipt);
            }
            let (kind, action, credential_id, previous_id, digest, epoch) = match &command.mutation
            {
                HpkeKeyLifecycleMutation::EnrollPeerCertificate {
                    certificate_sha256,
                    host_identity_sha256,
                    not_before_unix_seconds,
                    not_after_unix_seconds,
                } => {
                    if &current_host_identity != host_identity_sha256 {
                        return Err(KeyAgentServiceError::LifecycleConflict);
                    }
                    let epoch = Self::next_peer_certificate_epoch(&mut tx, command).await?;
                    sqlx::query(
                        "INSERT INTO eghil_runtime_hpke_peer_certificates (authority_key,node_id,certificate_sha256,host_identity_sha256,certificate_epoch,status,not_before,not_after) VALUES (?,?,?,?,?,'active',?,?)"
                    ).bind(&command.authority_key).bind(&command.node_id).bind(certificate_sha256)
                        .bind(host_identity_sha256).bind(epoch)
                        .bind(Self::lifecycle_timestamp(*not_before_unix_seconds)?)
                        .bind(Self::lifecycle_timestamp(*not_after_unix_seconds)?)
                        .execute(&mut *tx).await.map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
                    (
                        "peer_certificate",
                        "enrolled",
                        certificate_sha256.clone(),
                        None,
                        certificate_sha256.clone(),
                        epoch,
                    )
                }
                HpkeKeyLifecycleMutation::RotatePeerCertificate {
                    current_certificate_sha256,
                    expected_epoch,
                    new_certificate_sha256,
                    host_identity_sha256,
                    not_before_unix_seconds,
                    not_after_unix_seconds,
                } => {
                    if &current_host_identity != host_identity_sha256 {
                        return Err(KeyAgentServiceError::LifecycleConflict);
                    }
                    let expected = Self::positive_i64(*expected_epoch)?;
                    let epoch = Self::next_peer_certificate_epoch(&mut tx, command).await?;
                    let update = sqlx::query(
                        "UPDATE eghil_runtime_hpke_peer_certificates SET status='retired' WHERE authority_key=? AND node_id=? AND certificate_sha256=? AND host_identity_sha256=? AND certificate_epoch=? AND status='active'"
                    ).bind(&command.authority_key).bind(&command.node_id).bind(current_certificate_sha256)
                        .bind(host_identity_sha256).bind(expected).execute(&mut *tx).await
                        .map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
                    if update.rows_affected() != 1 {
                        return Err(KeyAgentServiceError::LifecycleConflict);
                    }
                    sqlx::query(
                        "INSERT INTO eghil_runtime_hpke_peer_certificates (authority_key,node_id,certificate_sha256,host_identity_sha256,certificate_epoch,status,not_before,not_after) VALUES (?,?,?,?,?,'active',?,?)"
                    ).bind(&command.authority_key).bind(&command.node_id).bind(new_certificate_sha256)
                        .bind(host_identity_sha256).bind(epoch)
                        .bind(Self::lifecycle_timestamp(*not_before_unix_seconds)?)
                        .bind(Self::lifecycle_timestamp(*not_after_unix_seconds)?)
                        .execute(&mut *tx).await.map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
                    (
                        "peer_certificate",
                        "rotated",
                        new_certificate_sha256.clone(),
                        Some(current_certificate_sha256.clone()),
                        new_certificate_sha256.clone(),
                        epoch,
                    )
                }
                HpkeKeyLifecycleMutation::RevokePeerCertificate {
                    certificate_sha256,
                    expected_epoch,
                } => {
                    let expected = Self::positive_i64(*expected_epoch)?;
                    let update = sqlx::query(
                        "UPDATE eghil_runtime_hpke_peer_certificates SET status='revoked',revoked_at=UTC_TIMESTAMP(6) WHERE authority_key=? AND node_id=? AND certificate_sha256=? AND certificate_epoch=? AND status='active'"
                    ).bind(&command.authority_key).bind(&command.node_id).bind(certificate_sha256).bind(expected)
                        .execute(&mut *tx).await.map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
                    if update.rows_affected() != 1 {
                        return Err(KeyAgentServiceError::LifecycleConflict);
                    }
                    (
                        "peer_certificate",
                        "revoked",
                        certificate_sha256.clone(),
                        None,
                        certificate_sha256.clone(),
                        expected,
                    )
                }
                HpkeKeyLifecycleMutation::EnrollRecipientKey {
                    recipient_key_id,
                    public_key_sha256,
                    not_before_unix_seconds,
                    not_after_unix_seconds,
                } => {
                    let epoch = Self::next_recipient_key_epoch(&mut tx, command).await?;
                    sqlx::query(
                        "INSERT INTO eghil_runtime_hpke_recipient_keys (authority_key,node_id,recipient_key_id,public_key_sha256,key_epoch,status,not_before,not_after) VALUES (?,?,?,?,?,'active',?,?)"
                    ).bind(&command.authority_key).bind(&command.node_id).bind(recipient_key_id)
                        .bind(public_key_sha256).bind(epoch)
                        .bind(Self::lifecycle_timestamp(*not_before_unix_seconds)?)
                        .bind(Self::lifecycle_timestamp(*not_after_unix_seconds)?)
                        .execute(&mut *tx).await.map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
                    (
                        "recipient_key",
                        "enrolled",
                        recipient_key_id.clone(),
                        None,
                        public_key_sha256.clone(),
                        epoch,
                    )
                }
                HpkeKeyLifecycleMutation::RotateRecipientKey {
                    current_recipient_key_id,
                    expected_epoch,
                    new_recipient_key_id,
                    new_public_key_sha256,
                    not_before_unix_seconds,
                    not_after_unix_seconds,
                } => {
                    let expected = Self::positive_i64(*expected_epoch)?;
                    let epoch = Self::next_recipient_key_epoch(&mut tx, command).await?;
                    let update = sqlx::query(
                        "UPDATE eghil_runtime_hpke_recipient_keys SET status='retired' WHERE authority_key=? AND node_id=? AND recipient_key_id=? AND key_epoch=? AND status='active'"
                    ).bind(&command.authority_key).bind(&command.node_id).bind(current_recipient_key_id).bind(expected)
                        .execute(&mut *tx).await.map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
                    if update.rows_affected() != 1 {
                        return Err(KeyAgentServiceError::LifecycleConflict);
                    }
                    sqlx::query(
                        "INSERT INTO eghil_runtime_hpke_recipient_keys (authority_key,node_id,recipient_key_id,public_key_sha256,key_epoch,status,not_before,not_after) VALUES (?,?,?,?,?,'active',?,?)"
                    ).bind(&command.authority_key).bind(&command.node_id).bind(new_recipient_key_id)
                        .bind(new_public_key_sha256).bind(epoch)
                        .bind(Self::lifecycle_timestamp(*not_before_unix_seconds)?)
                        .bind(Self::lifecycle_timestamp(*not_after_unix_seconds)?)
                        .execute(&mut *tx).await.map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
                    (
                        "recipient_key",
                        "rotated",
                        new_recipient_key_id.clone(),
                        Some(current_recipient_key_id.clone()),
                        new_public_key_sha256.clone(),
                        epoch,
                    )
                }
                HpkeKeyLifecycleMutation::RevokeRecipientKey {
                    recipient_key_id,
                    expected_epoch,
                } => {
                    let expected = Self::positive_i64(*expected_epoch)?;
                    let digest: String = sqlx::query_scalar(
                        "SELECT public_key_sha256 FROM eghil_runtime_hpke_recipient_keys WHERE authority_key=? AND node_id=? AND recipient_key_id=? AND key_epoch=? AND status='active' FOR UPDATE"
                    ).bind(&command.authority_key).bind(&command.node_id).bind(recipient_key_id).bind(expected)
                        .fetch_optional(&mut *tx).await.map_err(|_| KeyAgentServiceError::LifecycleConflict)?
                        .ok_or(KeyAgentServiceError::LifecycleConflict)?;
                    let update = sqlx::query(
                        "UPDATE eghil_runtime_hpke_recipient_keys SET status='revoked',revoked_at=UTC_TIMESTAMP(6) WHERE authority_key=? AND node_id=? AND recipient_key_id=? AND key_epoch=? AND status='active'"
                    ).bind(&command.authority_key).bind(&command.node_id).bind(recipient_key_id).bind(expected)
                        .execute(&mut *tx).await.map_err(|_| KeyAgentServiceError::LifecycleConflict)?;
                    if update.rows_affected() != 1 {
                        return Err(KeyAgentServiceError::LifecycleConflict);
                    }
                    (
                        "recipient_key",
                        "revoked",
                        recipient_key_id.clone(),
                        None,
                        digest,
                        expected,
                    )
                }
            };
            let event_id = Uuid::new_v4();
            if Self::append_lifecycle_event(
                &mut tx,
                command,
                &command_digest,
                event_id,
                kind,
                action,
                &credential_id,
                previous_id.as_deref(),
                &digest,
                epoch,
            )
            .await
            .is_err()
            {
                let _ = tx.rollback().await;
                return self
                    .reconcile_lifecycle_receipt(command, &command_digest)
                    .await;
            }
            let receipt = HpkeKeyLifecycleReceipt {
                event_id,
                correlation_id: command.correlation_id,
                credential_kind: kind,
                action: Self::lifecycle_action(action)?,
                credential_id,
                epoch: u64::try_from(epoch).map_err(|_| KeyAgentServiceError::LifecycleConflict)?,
            };
            match tx.commit().await {
                Ok(()) => Ok(receipt),
                Err(_) => {
                    self.reconcile_lifecycle_receipt(command, &command_digest)
                        .await
                }
            }
        })
    }
}

// The listener and the request handler share this dedicated key-agent store.
// Peer lookup deliberately uses only `agent_pool` (the `eghil_key_agent`
// credential), never the more privileged issuer pool.
impl KeyAgentPeerIdentityResolver for MySqlHpkeKeyAgentStore {
    fn resolve_active_host<'a>(
        &'a self,
        client_certificate_sha256: &'a str,
    ) -> BoxFuture<'a, Result<ResolvedKeyAgentPeerIdentity, KeyAgentServiceError>> {
        Box::pin(async move {
            if !is_lowercase_sha256(client_certificate_sha256) {
                return Err(KeyAgentServiceError::UnauthenticatedPeer);
            }

            let row = sqlx::query(
                r#"
                SELECT c.authority_key, c.node_id, c.host_identity_sha256
                FROM eghil_runtime_hpke_peer_certificates c
                JOIN eghil_runtime_fleet_expected_host_identities i
                  ON i.authority_key=c.authority_key AND i.node_id=c.node_id
                 AND i.host_identity_sha256=c.host_identity_sha256
                WHERE c.certificate_sha256=?
                  AND c.status='active' AND c.revoked_at IS NULL
                  AND c.not_before<=UTC_TIMESTAMP(6)
                  AND c.not_after>UTC_TIMESTAMP(6)
                  AND SUBSTRING_INDEX(CURRENT_USER(),'@',1)='eghil_key_agent'
                "#,
            )
            .bind(client_certificate_sha256)
            .fetch_optional(&self.agent_pool)
            .await
            .map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)?
            .ok_or(KeyAgentServiceError::UnauthenticatedPeer)?;

            let identity = ResolvedKeyAgentPeerIdentity {
                authority_key: row
                    .try_get("authority_key")
                    .map_err(|_| KeyAgentServiceError::UnauthenticatedPeer)?,
                node_id: row
                    .try_get("node_id")
                    .map_err(|_| KeyAgentServiceError::UnauthenticatedPeer)?,
                host_identity_sha256: row
                    .try_get("host_identity_sha256")
                    .map_err(|_| KeyAgentServiceError::UnauthenticatedPeer)?,
            };
            if !is_lowercase_sha256(&identity.host_identity_sha256) {
                return Err(KeyAgentServiceError::UnauthenticatedPeer);
            }
            Ok(identity)
        })
    }
}

fn is_lowercase_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .as_bytes()
            .iter()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
}
