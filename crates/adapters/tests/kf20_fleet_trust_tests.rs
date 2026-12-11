//! KF20 database-backed trust-policy, expected-host-identity and challenge tests.
//!
//! These tests apply the full migrations to a disposable database, then use separate
//! `eghil_platform` and `eghil_trust_verifier` principals. They are ignored by default.
//!
//! PostgreSQL requires `KF20_MIGRATIONS_POSTGRES_URL` (migration owner/admin),
//! `DATABASE_URL` (platform principal), and `KF20_TRUST_DATABASE_URL` (verifier).
//! MySQL requires `KF20_MIGRATIONS_MYSQL_URL` (migration admin), `MYSQL_URL`
//! (platform principal), `KF20_TRUST_MYSQL_URL` (verifier), and
//! `KF23_KEY_AGENT_MYSQL_URL` (least-privilege key-agent account).
//! PostgreSQL additionally requires `KF23_KEY_AGENT_POSTGRES_URL` (key-agent role).
//! The KF23 checks exercise real KF20 parent rows and prove DB-level grant/audit
//! atomicity, single-consumer concurrency, terminal-event uniqueness and role scope.
//! They do not replace tests of the future mTLS listener or protected HPKE provider.

use eghil_contracts::{
    RuntimeFleetAttestationChallenge, RuntimeFleetExpectedHostIdentityBinding,
    RuntimeFleetHostAttestationReceipt, RuntimeFleetMemberStatus, RuntimeFleetMembershipTransition,
    RuntimeFleetTrustLedger, RuntimeFleetTrustPolicy, RuntimeHostAttestationStatement,
    RuntimeProviderEvidenceReceipt, RuntimeProviderIdentityStatement, RuntimeServingFleetAuthority,
    KF20_HOST_ATTESTATION_SCHEMA, KF21_PROVIDER_IDENTITY_SCHEMA,
};
use uuid::Uuid;

fn policy(authority_key: &str) -> RuntimeFleetTrustPolicy {
    RuntimeFleetTrustPolicy {
        authority_key: authority_key.to_owned(),
        operation_id: Uuid::new_v4(),
        policy_epoch: 1,
        trust_root_sha256: "a".repeat(64),
        identity_provider_root_sha256: "b".repeat(64),
        minimum_protocol_version: 20,
        max_attestation_ttl_ms: 120_000,
        max_attestation_age_ms: 180_000,
        clock_skew_allowance_ms: 10_000,
        require_hardware_backed: false,
        allowed_identity_issuers: vec!["test-provider".to_owned()],
        required_runtime_measurement_sha256: None,
    }
}

fn expected_member(authority_key: &str, node_id: &str) -> RuntimeFleetMembershipTransition {
    RuntimeFleetMembershipTransition {
        authority_key: authority_key.to_owned(),
        node_id: node_id.to_owned(),
        operation_id: Uuid::new_v4(),
        expected_membership_epoch: None,
        next_status: RuntimeFleetMemberStatus::Expected,
        node_incarnation_id: None,
        protocol_version: 0,
        capabilities_sha256: None,
        failure_code: None,
    }
}

fn binding(
    authority_key: &str,
    node_id: &str,
    identity_epoch: u64,
) -> RuntimeFleetExpectedHostIdentityBinding {
    RuntimeFleetExpectedHostIdentityBinding {
        authority_key: authority_key.to_owned(),
        node_id: node_id.to_owned(),
        operation_id: Uuid::new_v4(),
        identity_epoch,
        host_identity_issuer: "test-provider".to_owned(),
        host_identity_sha256: if identity_epoch == 1 {
            "c".repeat(64)
        } else {
            "d".repeat(64)
        },
    }
}

fn challenge(
    authority_key: &str,
    node_id: &str,
    epoch: u64,
    policy: &RuntimeFleetTrustPolicy,
) -> RuntimeFleetAttestationChallenge {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    RuntimeFleetAttestationChallenge {
        authority_key: authority_key.to_owned(),
        node_id: node_id.to_owned(),
        challenge_id: Uuid::new_v4(),
        host_identity_epoch: epoch,
        policy_epoch: policy.policy_epoch,
        trust_root_sha256: policy.trust_root_sha256.clone(),
        identity_provider_root_sha256: policy.identity_provider_root_sha256.clone(),
        nonce: Uuid::new_v4().simple().to_string(),
        issued_at_unix_ms: now,
        expires_at_unix_ms: now + 30_000,
    }
}

fn digest(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(bytes);
    let mut output = String::with_capacity(64);
    for byte in hash {
        use std::fmt::Write as _;
        let _ = write!(&mut output, "{byte:02x}");
    }
    output
}

// This helper creates structurally valid receipt rows to test the atomic database
// consume boundary. Its synthetic signature is deliberately NOT cryptographic proof;
// real Ed25519 role/canonical-byte verification is exercised by the manager unit tests.
fn valid_receipt(
    challenge: &RuntimeFleetAttestationChallenge,
    policy: &RuntimeFleetTrustPolicy,
    binding: &RuntimeFleetExpectedHostIdentityBinding,
) -> RuntimeFleetHostAttestationReceipt {
    let statement = RuntimeHostAttestationStatement {
        schema: KF20_HOST_ATTESTATION_SCHEMA.to_owned(),
        authority_key: challenge.authority_key.clone(),
        node_id: challenge.node_id.clone(),
        node_incarnation_id: Uuid::new_v4(),
        challenge_id: challenge.challenge_id,
        challenge_nonce: challenge.nonce.clone(),
        host_identity_epoch: challenge.host_identity_epoch,
        issued_at_unix_ms: challenge.issued_at_unix_ms,
        expires_at_unix_ms: challenge.expires_at_unix_ms,
        protocol_version: 20,
        capabilities_sha256: "a".repeat(64),
        executable_bundle_sha256: "b".repeat(64),
        runtime_measurement_sha256: "c".repeat(64),
        host_identity_issuer: binding.host_identity_issuer.clone(),
        host_identity_sha256: binding.host_identity_sha256.clone(),
        boot_id_sha256: "d".repeat(64),
        hardware_backed: false,
    };
    let signed_statement = serde_json::to_vec(&statement).unwrap();
    let native_evidence_sha256 = digest(b"synthetic-native-provider-evidence");
    let provider_statement = RuntimeProviderIdentityStatement {
        schema: KF21_PROVIDER_IDENTITY_SCHEMA.to_owned(),
        authority_key: challenge.authority_key.clone(),
        node_id: challenge.node_id.clone(),
        identity_epoch: challenge.host_identity_epoch,
        challenge_nonce: challenge.nonce.clone(),
        host_identity_issuer: binding.host_identity_issuer.clone(),
        host_identity_sha256: binding.host_identity_sha256.clone(),
        boot_id_sha256: statement.boot_id_sha256.clone(),
        runtime_measurement_sha256: statement.runtime_measurement_sha256.clone(),
        hardware_backed: statement.hardware_backed,
        serving_key_id: "serving-test".to_owned(),
        serving_public_key_sha256: digest(b"synthetic-serving-public-key"),
        issued_at_unix_ms: challenge.issued_at_unix_ms,
        expires_at_unix_ms: challenge.expires_at_unix_ms,
        provider_id: Some("test-provider".to_owned()),
        evidence_format: Some("fixture/native-v1".to_owned()),
        evidence_sha256: Some(native_evidence_sha256.clone()),
        verifier_id: Some("test-native-verifier".to_owned()),
        verifier_version: Some("1.0.0".to_owned()),
    };
    let provider_signed_statement = serde_json::to_vec(&provider_statement).unwrap();
    let provider_evidence = RuntimeProviderEvidenceReceipt {
        statement_sha256: digest(&provider_signed_statement),
        signed_statement: provider_signed_statement,
        signature_envelope_json: format!(
            r#"{{"alg":"ed25519","key_id":"test-provider-key","sig":"{}"}}"#,
            "0".repeat(128)
        ),
        provider_id: "test-provider".to_owned(),
        evidence_format: "fixture/native-v1".to_owned(),
        evidence_sha256: native_evidence_sha256,
        verifier_id: "test-native-verifier".to_owned(),
        verifier_version: "1.0.0".to_owned(),
    };
    RuntimeFleetHostAttestationReceipt {
        attestation_id: Uuid::new_v4(),
        authority_key: challenge.authority_key.clone(),
        node_id: challenge.node_id.clone(),
        node_incarnation_id: statement.node_incarnation_id,
        challenge_id: challenge.challenge_id,
        challenge_nonce: challenge.nonce.clone(),
        key_id: "serving-test".to_owned(),
        statement_sha256: digest(&signed_statement),
        signed_statement,
        signature_envelope_json: r#"{"alg":"ed25519","key_id":"serving-test","sig":"AA=="}"#
            .to_owned(),
        trust_root_sha256: policy.trust_root_sha256.clone(),
        policy_epoch: policy.policy_epoch,
        protocol_version: statement.protocol_version,
        capabilities_sha256: statement.capabilities_sha256.clone(),
        executable_bundle_sha256: statement.executable_bundle_sha256.clone(),
        runtime_measurement_sha256: statement.runtime_measurement_sha256.clone(),
        host_identity_issuer: statement.host_identity_issuer.clone(),
        host_identity_sha256: statement.host_identity_sha256.clone(),
        host_identity_epoch: statement.host_identity_epoch,
        boot_id_sha256: statement.boot_id_sha256.clone(),
        hardware_backed: statement.hardware_backed,
        issued_at_unix_ms: statement.issued_at_unix_ms,
        expires_at_unix_ms: statement.expires_at_unix_ms,
        provider_evidence: Some(provider_evidence),
    }
}

#[cfg(feature = "mysql")]
async fn provision_mysql_test_principals(pool: &sqlx::MySqlPool) {
    let database: String = sqlx::query_scalar("SELECT DATABASE()")
        .fetch_one(pool)
        .await
        .unwrap();
    assert!(
        !database.is_empty()
            && database
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_'),
        "test database identifier must be simple ASCII alphanumeric/underscore"
    );
    // Fixed credentials exist only inside this explicitly isolated disposable test DB.
    sqlx::query(
        "CREATE USER IF NOT EXISTS 'eghil_platform'@'%' IDENTIFIED BY 'kf20_test_platform_only'",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("ALTER USER 'eghil_platform'@'%' IDENTIFIED BY 'kf20_test_platform_only'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("CREATE USER IF NOT EXISTS 'eghil_trust_verifier'@'%' IDENTIFIED BY 'kf20_test_verifier_only'")
        .execute(pool).await.unwrap();
    sqlx::query("ALTER USER 'eghil_trust_verifier'@'%' IDENTIFIED BY 'kf20_test_verifier_only'")
        .execute(pool)
        .await
        .unwrap();

    let tables = [
        "eghil_runtime_fleet_heads",
        "eghil_runtime_fleet_members",
        "eghil_runtime_fleet_member_events",
        "eghil_runtime_fleet_head_events",
        "eghil_runtime_serving_nodes",
        "eghil_runtime_serving_admission_leases",
        "eghil_runtime_fleet_trust_policies",
        "eghil_runtime_fleet_trust_policy_events",
        "eghil_runtime_fleet_expected_host_identities",
        "eghil_runtime_fleet_expected_host_identity_events",
        "eghil_runtime_fleet_host_attestations",
        "eghil_runtime_hpke_key_agent_audit",
    ];
    for table in tables {
        let privilege = if matches!(
            table,
            "eghil_runtime_fleet_heads"
                | "eghil_runtime_fleet_members"
                | "eghil_runtime_fleet_member_events"
                | "eghil_runtime_fleet_head_events"
        ) {
            "SELECT, INSERT, UPDATE"
        } else {
            "SELECT"
        };
        let sql = format!("GRANT {privilege} ON `{database}`.`{table}` TO 'eghil_platform'@'%'");
        sqlx::query(&sql).execute(pool).await.unwrap();
    }
    for table in [
        "eghil_runtime_hpke_peer_certificates",
        "eghil_runtime_hpke_recipient_keys",
    ] {
        let sql = format!("REVOKE SELECT, INSERT, UPDATE ON `{database}`.`{table}` FROM 'eghil_trust_verifier'@'%' ");
        sqlx::query(&sql).execute(pool).await.unwrap();
    }
    for (table, privileges) in [
        ("eghil_runtime_fleet_members", "SELECT"),
        ("eghil_runtime_serving_admission_leases", "SELECT"),
        (
            "eghil_runtime_fleet_trust_policies",
            "SELECT, INSERT, UPDATE",
        ),
        ("eghil_runtime_fleet_trust_policy_events", "SELECT, INSERT"),
        (
            "eghil_runtime_fleet_expected_host_identities",
            "SELECT, INSERT, UPDATE",
        ),
        (
            "eghil_runtime_fleet_expected_host_identity_events",
            "SELECT, INSERT",
        ),
        (
            "eghil_runtime_fleet_attestation_challenges",
            "SELECT, INSERT, UPDATE",
        ),
        ("eghil_runtime_fleet_host_attestations", "SELECT, INSERT"),
        ("eghil_runtime_hpke_peer_certificates", "SELECT, INSERT"),
        ("eghil_runtime_hpke_recipient_keys", "SELECT, INSERT"),
        ("eghil_runtime_hpke_key_agent_grants", "SELECT, INSERT"),
    ] {
        let sql =
            format!("GRANT {privileges} ON `{database}`.`{table}` TO 'eghil_trust_verifier'@'%'");
        sqlx::query(&sql).execute(pool).await.unwrap();
    }
    for table in [
        "eghil_runtime_hpke_peer_certificates",
        "eghil_runtime_hpke_recipient_keys",
    ] {
        let sql = format!("GRANT UPDATE (status, revoked_at) ON `{database}`.`{table}` TO 'eghil_trust_verifier'@'%' ");
        sqlx::query(&sql).execute(pool).await.unwrap();
    }
}

#[cfg(feature = "postgres")]
mod postgres_tests {
    use super::*;
    #[cfg(feature = "kf23-key-agent-postgres")]
    use adapters::database::postgres::PgHpkeKeyAgentStore;
    use adapters::database::postgres::{
        PgPoolOptions, PgRuntimeFleetTrustLedger, PgRuntimeServingFleetAuthority,
    };

    #[cfg(feature = "kf23-key-agent-postgres")]
    use eghil_contracts::key_agent::{
        ArtifactHpkeKeyLifecycleAdmin, ArtifactKeyAgentAudit, ArtifactKeyAgentGrantRegistrar,
        ArtifactReleaseCapabilityClaimsV1, HpkeKeyLifecycleCommand, HpkeKeyLifecycleMutation,
        KeyAgentAuditEvent, KeyAgentAuditOutcome, KeyAgentPeerIdentityResolver,
        KF23_KEY_AGENT_AUDIENCE, KF23_KEY_AGENT_CAPABILITY_SCHEMA, KF23_KEY_AGENT_HPKE_SUITE,
    };

    #[cfg(feature = "kf23-key-agent-postgres")]
    fn kf23_claims(
        challenge_id: Uuid,
        attestation_id: Uuid,
        identity: &RuntimeFleetExpectedHostIdentityBinding,
    ) -> ArtifactReleaseCapabilityClaimsV1 {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        ArtifactReleaseCapabilityClaimsV1 {
            schema: KF23_KEY_AGENT_CAPABILITY_SCHEMA.to_owned(),
            issuer: "kf23-test-release-authority".to_owned(),
            audience: KF23_KEY_AGENT_AUDIENCE.to_owned(),
            jti: format!("jti:{}", Uuid::new_v4()),
            grant_id: format!("grant:{}", Uuid::new_v4()),
            challenge_id: challenge_id.to_string(),
            host_identity_sha256: identity.host_identity_sha256.clone(),
            client_certificate_sha256: "f".repeat(64),
            evidence_receipt_id: attestation_id.to_string(),
            tenant_id: "tenant-kf23-test".to_owned(),
            artifact_id: "artifact-kf23-test".to_owned(),
            release_id: "release-kf23-test".to_owned(),
            recipient_key_id: "recipient-kf23-test".to_owned(),
            recipient_public_key_sha256: "e".repeat(64),
            envelope_sha256: digest(b"kf23-test-hpke-envelope"),
            aad_sha256: digest(b"kf23-test-aad-context"),
            runtime_generation: 1,
            fencing_token: 1,
            policy_epoch: 1,
            issued_at_unix_seconds: now,
            expires_at_unix_seconds: now + 120,
            single_use: true,
            hpke_suite: KF23_KEY_AGENT_HPKE_SUITE.to_owned(),
            hpke_mode: "base".to_owned(),
        }
    }

    #[cfg(feature = "kf23-key-agent-postgres")]
    async fn pg_insert_kf23_enrollment(
        trust: &PgPool,
        authority: &str,
        node: &str,
        identity: &RuntimeFleetExpectedHostIdentityBinding,
        claims: &ArtifactReleaseCapabilityClaimsV1,
    ) {
        sqlx::query(
            "INSERT INTO eghil_runtime_hpke_peer_certificates (authority_key,node_id,certificate_sha256,host_identity_sha256,certificate_epoch,status,not_before,not_after) VALUES ($1,$2,$3,$4,1,'active',clock_timestamp()-interval '1 minute',clock_timestamp()+interval '10 minutes')"
        ).bind(authority).bind(node).bind(&claims.client_certificate_sha256)
            .bind(&identity.host_identity_sha256).execute(trust).await.unwrap();
        sqlx::query(
            "INSERT INTO eghil_runtime_hpke_recipient_keys (authority_key,node_id,recipient_key_id,public_key_sha256,key_epoch,status,not_before,not_after) VALUES ($1,$2,$3,$4,1,'active',clock_timestamp()-interval '1 minute',clock_timestamp()+interval '10 minutes')"
        ).bind(authority).bind(node).bind(&claims.recipient_key_id)
            .bind(&claims.recipient_public_key_sha256).execute(trust).await.unwrap();
    }

    #[cfg(feature = "kf23-key-agent-postgres")]
    async fn pg_try_consume(
        pool: &PgPool,
        claims: &ArtifactReleaseCapabilityClaimsV1,
        expected_digest: &str,
    ) -> bool {
        let mut tx = pool.begin().await.unwrap();
        let row = sqlx::query("SELECT claims_sha256,consumed_at,expires_at>clock_timestamp() AS live FROM eghil_runtime_hpke_key_agent_grants WHERE jti=$1 FOR UPDATE")
            .bind(&claims.jti).fetch_optional(&mut *tx).await.unwrap();
        let Some(row) = row else {
            let _ = tx.rollback().await;
            return false;
        };
        let stored: String = row.try_get("claims_sha256").unwrap();
        let consumed: Option<time::OffsetDateTime> = row.try_get("consumed_at").unwrap();
        let live: bool = row.try_get("live").unwrap();
        if stored != expected_digest || consumed.is_some() || !live {
            let _ = tx.rollback().await;
            return false;
        }
        let updated = sqlx::query("UPDATE eghil_runtime_hpke_key_agent_grants SET consumed_at=clock_timestamp() WHERE jti=$1 AND consumed_at IS NULL AND expires_at>clock_timestamp()")
            .bind(&claims.jti).execute(&mut *tx).await;
        if !matches!(updated, Ok(ref result) if result.rows_affected() == 1) {
            let _ = tx.rollback().await;
            return false;
        }
        let audit = sqlx::query(
            "INSERT INTO eghil_runtime_hpke_key_agent_audit (event_id,outcome,jti,grant_id,challenge_id,attestation_id,authority_key,node_id,host_identity_sha256,client_certificate_sha256,tenant_id,artifact_id,release_id,recipient_key_id,recipient_public_key_sha256,envelope_sha256,aad_sha256,runtime_generation,fencing_token,policy_epoch) SELECT $1,'authorization_consumed',g.jti,g.grant_id,g.challenge_id,g.attestation_id,g.authority_key,g.node_id,g.host_identity_sha256,g.client_certificate_sha256,g.tenant_id,g.artifact_id,g.release_id,g.recipient_key_id,g.recipient_public_key_sha256,g.envelope_sha256,g.aad_sha256,g.runtime_generation,g.fencing_token,g.policy_epoch FROM eghil_runtime_hpke_key_agent_grants g WHERE g.jti=$2 AND g.consumed_at IS NOT NULL"
        ).bind(Uuid::new_v4()).bind(&claims.jti).execute(&mut *tx).await;
        if !matches!(audit, Ok(ref result) if result.rows_affected() == 1) {
            let _ = tx.rollback().await;
            return false;
        }
        tx.commit().await.is_ok()
    }

    #[cfg(feature = "kf23-key-agent-postgres")]
    async fn exercise_kf23_pg_database_invariants(
        trust: &PgPool,
        agent: &PgPool,
        observer: &PgPool,
        authority: &str,
        node: &str,
        receipt: &RuntimeFleetHostAttestationReceipt,
        identity: &RuntimeFleetExpectedHostIdentityBinding,
        challenge_id: Uuid,
    ) {
        let claims = kf23_claims(challenge_id, receipt.attestation_id, identity);
        pg_insert_kf23_enrollment(trust, authority, node, identity, &claims).await;
        let issuer = PgHpkeKeyAgentStore::new(trust.clone(), agent.clone());
        assert_eq!(
            issuer
                .resolve_active_host(&claims.client_certificate_sha256)
                .await
                .unwrap(),
            identity.host_identity_sha256,
            "a TLS-verified certificate must resolve only to its current enrolled host identity",
        );
        assert!(
            issuer.resolve_active_host(&"d".repeat(64)).await.is_err(),
            "an unenrolled certificate digest must not resolve"
        );
        assert!(
            issuer.resolve_active_host(&"F".repeat(64)).await.is_err(),
            "non-canonical uppercase certificate digests must fail closed"
        );
        let competing_issuer = PgHpkeKeyAgentStore::new(trust.clone(), agent.clone());
        let mut competing_claims = claims.clone();
        competing_claims.jti = format!("jti:{}", Uuid::new_v4());
        competing_claims.grant_id = format!("grant:{}", Uuid::new_v4());
        let competing_now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        competing_claims.issued_at_unix_seconds = competing_now;
        competing_claims.expires_at_unix_seconds = competing_now + 120;
        // Two independent issuer instances race to reserve one KF20 challenge.
        // The unique challenge constraint chooses one canonical claims snapshot;
        // the losing issuer must reconcile that exact winner, not mint another.
        let (first_result, competing_result) = tokio::join!(
            issuer.register_issued_grant(&claims),
            competing_issuer.register_issued_grant(&competing_claims),
        );
        let first_registration = first_result.unwrap();
        let competing_registration = competing_result.unwrap();
        assert_eq!(
            first_registration, competing_registration,
            "concurrent issuers must converge on exactly one canonical reservation"
        );
        let claims = first_registration;
        // Simulate issuer process restart after COMMIT but before the response
        // reached the caller: regenerated per-attempt identifiers and times
        // must recover the exact stored claims by stable challenge id.
        let mut retry_claims = claims.clone();
        retry_claims.jti = format!("jti:{}", Uuid::new_v4());
        retry_claims.grant_id = format!("grant:{}", Uuid::new_v4());
        let retry_now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        retry_claims.issued_at_unix_seconds = retry_now;
        retry_claims.expires_at_unix_seconds = retry_now + 120;
        drop(issuer);
        let restarted_issuer = PgHpkeKeyAgentStore::new(trust.clone(), agent.clone());
        let recovered = restarted_issuer
            .register_issued_grant(&retry_claims)
            .await
            .unwrap();
        assert_eq!(
            recovered, claims,
            "uncertain-commit retry must re-use the exact persisted claims"
        );
        let mut conflicting_retry = retry_claims.clone();
        conflicting_retry.envelope_sha256 = digest(b"different-envelope-must-not-reuse-challenge");
        assert!(
            restarted_issuer
                .register_issued_grant(&conflicting_retry)
                .await
                .is_err(),
            "same challenge with a different envelope intent must be rejected"
        );
        let canonical: Vec<u8> = sqlx::query_scalar(
            "SELECT claims_canonical_json FROM eghil_runtime_hpke_key_agent_grants WHERE challenge_id=$1"
        ).bind(challenge_id).fetch_one(trust).await.unwrap();
        assert_eq!(canonical, serde_json::to_vec(&claims).unwrap());
        let rows: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM eghil_runtime_hpke_key_agent_grants WHERE challenge_id=$1",
        )
        .bind(challenge_id)
        .fetch_one(trust)
        .await
        .unwrap();
        assert_eq!(
            rows, 1,
            "recovery must never create a second grant for the same challenge"
        );
        let expected_digest = digest(&serde_json::to_vec(&claims).unwrap());
        let role: String = sqlx::query_scalar("SELECT current_user::text")
            .fetch_one(agent)
            .await
            .unwrap();
        assert_eq!(role, "eghil_key_agent");
        let consume_column: bool = sqlx::query_scalar("SELECT has_column_privilege(current_user,'eghil_runtime_hpke_key_agent_grants','consumed_at','UPDATE')").fetch_one(agent).await.unwrap();
        let claims_column: bool = sqlx::query_scalar("SELECT has_column_privilege(current_user,'eghil_runtime_hpke_key_agent_grants','claims_sha256','UPDATE')").fetch_one(agent).await.unwrap();
        let can_issue: bool = sqlx::query_scalar("SELECT has_table_privilege(current_user,'eghil_runtime_hpke_key_agent_grants','INSERT')").fetch_one(agent).await.unwrap();
        let nonce_column: bool = sqlx::query_scalar("SELECT has_column_privilege(current_user,'eghil_runtime_fleet_attestation_challenges','nonce','SELECT')").fetch_one(agent).await.unwrap();
        assert!(consume_column && !claims_column && !can_issue && !nonce_column,
            "key-agent role may consume one column and append audit, but may not issue grants, rewrite claims or read challenge nonce");

        // Force the audit constraint to fail after the guarded consume UPDATE.
        // The explicit rollback must leave both the grant and audit unchanged.
        let mut tx = agent.begin().await.unwrap();
        sqlx::query("SELECT jti FROM eghil_runtime_hpke_key_agent_grants WHERE jti=$1 FOR UPDATE")
            .bind(&claims.jti)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        sqlx::query("UPDATE eghil_runtime_hpke_key_agent_grants SET consumed_at=clock_timestamp() WHERE jti=$1 AND consumed_at IS NULL")
            .bind(&claims.jti).execute(&mut *tx).await.unwrap();
        let rejected_audit = sqlx::query(
            "INSERT INTO eghil_runtime_hpke_key_agent_audit (event_id,outcome,jti,grant_id,challenge_id,attestation_id,authority_key,node_id,host_identity_sha256,client_certificate_sha256,tenant_id,artifact_id,release_id,recipient_key_id,recipient_public_key_sha256,envelope_sha256,aad_sha256,runtime_generation,fencing_token,policy_epoch) SELECT $1,'invalid_outcome',g.jti,g.grant_id,g.challenge_id,g.attestation_id,g.authority_key,g.node_id,g.host_identity_sha256,g.client_certificate_sha256,g.tenant_id,g.artifact_id,g.release_id,g.recipient_key_id,g.recipient_public_key_sha256,g.envelope_sha256,g.aad_sha256,g.runtime_generation,g.fencing_token,g.policy_epoch FROM eghil_runtime_hpke_key_agent_grants g WHERE g.jti=$2 AND g.consumed_at IS NOT NULL"
        ).bind(Uuid::new_v4()).bind(&claims.jti).execute(&mut *tx).await;
        assert!(
            rejected_audit.is_err(),
            "invalid audit outcome must be rejected by the real migration constraint"
        );
        tx.rollback().await.unwrap();
        let consumed_after_rollback: Option<time::OffsetDateTime> = sqlx::query_scalar(
            "SELECT consumed_at FROM eghil_runtime_hpke_key_agent_grants WHERE jti=$1",
        )
        .bind(&claims.jti)
        .fetch_one(agent)
        .await
        .unwrap();
        let audit_after_rollback: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM eghil_runtime_hpke_key_agent_audit WHERE jti=$1",
        )
        .bind(&claims.jti)
        .fetch_one(observer)
        .await
        .unwrap();
        assert!(
            consumed_after_rollback.is_none() && audit_after_rollback == 0,
            "failed audit must roll back grant consumption and leave no audit row"
        );

        // Two independent pool checkouts race on the same immutable grant.
        let (first, second) = tokio::join!(
            pg_try_consume(agent, &claims, &expected_digest),
            pg_try_consume(agent, &claims, &expected_digest),
        );
        assert_ne!(
            first, second,
            "exactly one concurrent transaction may consume a grant"
        );
        let consumed: Option<time::OffsetDateTime> = sqlx::query_scalar(
            "SELECT consumed_at FROM eghil_runtime_hpke_key_agent_grants WHERE jti=$1",
        )
        .bind(&claims.jti)
        .fetch_one(agent)
        .await
        .unwrap();
        let authorization_audits: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM eghil_runtime_hpke_key_agent_audit WHERE jti=$1 AND outcome='authorization_consumed'")
            .bind(&claims.jti).fetch_one(observer).await.unwrap();
        assert!(
            consumed.is_some() && authorization_audits == 1,
            "one winner must atomically commit one consumed state and one authorization audit"
        );
        assert!(
            restarted_issuer
                .register_issued_grant(&retry_claims)
                .await
                .is_err(),
            "an already consumed grant must never be resurrected by issuer reconciliation"
        );

        let terminal = sqlx::query(
            "INSERT INTO eghil_runtime_hpke_key_agent_audit (event_id,outcome,jti,grant_id,challenge_id,attestation_id,authority_key,node_id,host_identity_sha256,client_certificate_sha256,tenant_id,artifact_id,release_id,recipient_key_id,recipient_public_key_sha256,envelope_sha256,aad_sha256,runtime_generation,fencing_token,policy_epoch) SELECT $1,'decryption_succeeded',g.jti,g.grant_id,g.challenge_id,g.attestation_id,g.authority_key,g.node_id,g.host_identity_sha256,g.client_certificate_sha256,g.tenant_id,g.artifact_id,g.release_id,g.recipient_key_id,g.recipient_public_key_sha256,g.envelope_sha256,g.aad_sha256,g.runtime_generation,g.fencing_token,g.policy_epoch FROM eghil_runtime_hpke_key_agent_grants g WHERE g.jti=$2 AND g.consumed_at IS NOT NULL"
        ).bind(Uuid::new_v4()).bind(&claims.jti).execute(agent).await.unwrap();
        assert_eq!(terminal.rows_affected(), 1);
        let second_terminal = sqlx::query(
            "INSERT INTO eghil_runtime_hpke_key_agent_audit (event_id,outcome,jti,grant_id,challenge_id,attestation_id,authority_key,node_id,host_identity_sha256,client_certificate_sha256,tenant_id,artifact_id,release_id,recipient_key_id,recipient_public_key_sha256,envelope_sha256,aad_sha256,runtime_generation,fencing_token,policy_epoch) SELECT $1,'decryption_rejected',g.jti,g.grant_id,g.challenge_id,g.attestation_id,g.authority_key,g.node_id,g.host_identity_sha256,g.client_certificate_sha256,g.tenant_id,g.artifact_id,g.release_id,g.recipient_key_id,g.recipient_public_key_sha256,g.envelope_sha256,g.aad_sha256,g.runtime_generation,g.fencing_token,g.policy_epoch FROM eghil_runtime_hpke_key_agent_grants g WHERE g.jti=$2 AND g.consumed_at IS NOT NULL"
        ).bind(Uuid::new_v4()).bind(&claims.jti).execute(agent).await;
        assert!(
            second_terminal.is_err(),
            "only one terminal decryption outcome may be committed"
        );

        // Exercise real credential rotation/revocation through the adapter. A
        // rotation is a new immutable epoch; revocation is a second event for
        // that same epoch, which the lifecycle journal must permit exactly once.
        let lifecycle = PgHpkeKeyAgentStore::new(trust.clone(), agent.clone());
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let rotate_recipient = HpkeKeyLifecycleCommand {
            authority_key: authority.to_owned(),
            node_id: node.to_owned(),
            actor_id: "kf23-test-operator".to_owned(),
            reason_code: "scheduled_rotation".to_owned(),
            correlation_id: Uuid::new_v4(),
            mutation: HpkeKeyLifecycleMutation::RotateRecipientKey {
                current_recipient_key_id: claims.recipient_key_id.clone(),
                expected_epoch: 1,
                new_recipient_key_id: "recipient-kf23-rotated".to_owned(),
                new_public_key_sha256: "9".repeat(64),
                not_before_unix_seconds: now.saturating_sub(10),
                not_after_unix_seconds: now + 600,
            },
        };
        let rotated_recipient = lifecycle.apply(&rotate_recipient).await.unwrap();
        assert_eq!(
            (rotated_recipient.action, rotated_recipient.epoch),
            ("rotated", 2)
        );
        let replayed_rotation = lifecycle.apply(&rotate_recipient).await.unwrap();
        assert_eq!(
            rotated_recipient.event_id, replayed_rotation.event_id,
            "an identical lifecycle retry must return its original durable receipt"
        );
        let mut conflicting_correlation = rotate_recipient.clone();
        conflicting_correlation.reason_code = "emergency_rotation".to_owned();
        assert!(
            lifecycle.apply(&conflicting_correlation).await.is_err(),
            "a correlation ID cannot be rebound to a different command"
        );

        let revoke_recipient = HpkeKeyLifecycleCommand {
            authority_key: authority.to_owned(),
            node_id: node.to_owned(),
            actor_id: "kf23-test-operator".to_owned(),
            reason_code: "suspected_compromise".to_owned(),
            correlation_id: Uuid::new_v4(),
            mutation: HpkeKeyLifecycleMutation::RevokeRecipientKey {
                recipient_key_id: "recipient-kf23-rotated".to_owned(),
                expected_epoch: 2,
            },
        };
        let revoked_recipient = lifecycle.apply(&revoke_recipient).await.unwrap();
        assert_eq!(
            (revoked_recipient.action, revoked_recipient.epoch),
            ("revoked", 2)
        );
        assert_eq!(
            lifecycle.apply(&revoke_recipient).await.unwrap().event_id,
            revoked_recipient.event_id
        );

        let rotate_certificate = HpkeKeyLifecycleCommand {
            authority_key: authority.to_owned(),
            node_id: node.to_owned(),
            actor_id: "kf23-test-operator".to_owned(),
            reason_code: "scheduled_rotation".to_owned(),
            correlation_id: Uuid::new_v4(),
            mutation: HpkeKeyLifecycleMutation::RotatePeerCertificate {
                current_certificate_sha256: claims.client_certificate_sha256.clone(),
                expected_epoch: 1,
                new_certificate_sha256: "8".repeat(64),
                host_identity_sha256: identity.host_identity_sha256.clone(),
                not_before_unix_seconds: now.saturating_sub(10),
                not_after_unix_seconds: now + 600,
            },
        };
        let rotated_certificate = lifecycle.apply(&rotate_certificate).await.unwrap();
        assert_eq!(
            (rotated_certificate.action, rotated_certificate.epoch),
            ("rotated", 2)
        );
        assert_eq!(
            restarted_issuer
                .resolve_active_host(&"8".repeat(64))
                .await
                .unwrap(),
            identity.host_identity_sha256,
            "newly rotated active certificate must resolve to the same current host identity"
        );
        assert!(
            restarted_issuer
                .resolve_active_host(&claims.client_certificate_sha256)
                .await
                .is_err(),
            "retired predecessor certificate must no longer resolve after rotation"
        );
        let revoke_certificate = HpkeKeyLifecycleCommand {
            authority_key: authority.to_owned(),
            node_id: node.to_owned(),
            actor_id: "kf23-test-operator".to_owned(),
            reason_code: "suspected_compromise".to_owned(),
            correlation_id: Uuid::new_v4(),
            mutation: HpkeKeyLifecycleMutation::RevokePeerCertificate {
                certificate_sha256: "8".repeat(64),
                expected_epoch: 2,
            },
        };
        let revoked_certificate = lifecycle.apply(&revoke_certificate).await.unwrap();
        assert_eq!(
            (revoked_certificate.action, revoked_certificate.epoch),
            ("revoked", 2)
        );
        assert!(
            restarted_issuer
                .resolve_active_host(&claims.client_certificate_sha256)
                .await
                .is_err(),
            "a rotated certificate must stop resolving immediately"
        );
        assert!(
            restarted_issuer
                .resolve_active_host(&"8".repeat(64))
                .await
                .is_err(),
            "a revoked certificate must stop resolving immediately"
        );
        let post_revocation_success = KeyAgentAuditEvent {
            outcome: KeyAgentAuditOutcome::DecryptionSucceeded,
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
        };
        assert!(
            lifecycle
                .record_success_if_current(&claims, post_revocation_success)
                .await
                .is_err(),
            "the DEK success finalizer must re-check current certificate/key state after HPKE open"
        );
        assert!(
            lifecycle
                .apply(&HpkeKeyLifecycleCommand {
                    authority_key: authority.to_owned(),
                    node_id: node.to_owned(),
                    actor_id: "kf23-test-operator".to_owned(),
                    reason_code: "stale_epoch_attempt".to_owned(),
                    correlation_id: Uuid::new_v4(),
                    mutation: HpkeKeyLifecycleMutation::RevokeRecipientKey {
                        recipient_key_id: claims.recipient_key_id.clone(),
                        expected_epoch: 1,
                    },
                })
                .await
                .is_err(),
            "retired credential cannot be revoked again through a stale epoch"
        );

        let lifecycle_events: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM eghil_runtime_hpke_key_lifecycle_events WHERE authority_key=$1 AND node_id=$2",
        ).bind(authority).bind(node).fetch_one(trust).await.unwrap();
        assert_eq!(
            lifecycle_events, 4,
            "both rotations and revocations must be durably journaled"
        );
        let recipient_counter: i64 = sqlx::query_scalar(
            "SELECT last_epoch FROM eghil_runtime_hpke_credential_epoch_counters WHERE authority_key=$1 AND node_id=$2 AND credential_kind='recipient_key'",
        ).bind(authority).bind(node).fetch_one(trust).await.unwrap();
        let certificate_counter: i64 = sqlx::query_scalar(
            "SELECT last_epoch FROM eghil_runtime_hpke_credential_epoch_counters WHERE authority_key=$1 AND node_id=$2 AND credential_kind='peer_certificate'",
        ).bind(authority).bind(node).fetch_one(trust).await.unwrap();
        assert_eq!((recipient_counter, certificate_counter), (2, 2));
    }

    #[tokio::test]
    #[ignore = "requires isolated migrated PostgreSQL and separate platform/verifier principals"]
    async fn postgres_kf20_policy_identity_epoch_and_single_use_challenge() {
        let migration_url = std::env::var("KF20_MIGRATIONS_POSTGRES_URL").unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let migration_pool = PgPoolOptions::new()
            .max_connections(4)
            .connect(&migration_url)
            .await
            .unwrap();
        adapters::database::postgres::run_migrations(&migration_pool, &root)
            .await
            .unwrap();
        migration_pool.close().await;

        let platform_url = std::env::var("DATABASE_URL").unwrap();
        let platform_pool = PgPoolOptions::new()
            .max_connections(8)
            .connect(&platform_url)
            .await
            .unwrap();
        let trust_url = std::env::var("KF20_TRUST_DATABASE_URL").unwrap();
        let trust_pool = PgPoolOptions::new()
            .max_connections(8)
            .connect(&trust_url)
            .await
            .unwrap();
        let platform_can_insert_receipts: bool = sqlx::query_scalar(
            "SELECT has_table_privilege(current_user,'eghil_runtime_fleet_host_attestations','INSERT')",
        ).fetch_one(&platform_pool).await.unwrap();
        let platform_can_update_policy: bool = sqlx::query_scalar(
            "SELECT has_table_privilege(current_user,'eghil_runtime_fleet_trust_policies','UPDATE')",
        )
        .fetch_one(&platform_pool)
        .await
        .unwrap();
        let platform_can_read_challenges: bool = sqlx::query_scalar(
            "SELECT has_table_privilege(current_user,'eghil_runtime_fleet_attestation_challenges','SELECT')",
        ).fetch_one(&platform_pool).await.unwrap();
        let verifier_can_insert_receipts: bool = sqlx::query_scalar(
            "SELECT has_table_privilege(current_user,'eghil_runtime_fleet_host_attestations','INSERT')",
        ).fetch_one(&trust_pool).await.unwrap();
        assert!(
            !platform_can_insert_receipts,
            "ordinary platform principal must not forge host-attestation receipts"
        );
        assert!(
            !platform_can_update_policy,
            "ordinary platform principal must not rotate fleet trust policy"
        );
        assert!(
            !platform_can_read_challenges,
            "ordinary platform principal must not access single-use challenges"
        );
        assert!(
            verifier_can_insert_receipts,
            "dedicated verifier principal must append verified host-attestation receipts"
        );
        let fleet = PgRuntimeServingFleetAuthority::new(platform_pool.clone());
        let trust = PgRuntimeFleetTrustLedger::new(trust_pool.clone());
        let authority = format!("kf20-pg:{}", Uuid::new_v4());
        let node = "host-01";
        fleet
            .transition(expected_member(&authority, node))
            .await
            .unwrap();
        let trust_policy = policy(&authority);
        trust
            .write_policy(trust_policy.clone(), None)
            .await
            .unwrap();

        let first = binding(&authority, node, 1);
        trust
            .write_expected_host_identity(first.clone(), None)
            .await
            .unwrap();
        assert_eq!(
            trust
                .read_expected_host_identity(&authority, node)
                .await
                .unwrap(),
            Some(first.clone())
        );

        let first_challenge = challenge(&authority, node, 1, &trust_policy);
        trust
            .issue_challenge(first_challenge.clone())
            .await
            .unwrap();
        assert_eq!(
            trust
                .read_challenge(&authority, node, first_challenge.challenge_id)
                .await
                .unwrap(),
            Some(first_challenge.clone())
        );
        let first_receipt = valid_receipt(&first_challenge, &trust_policy, &first);
        let (consume_a, consume_b) = tokio::join!(
            trust.consume_verified(first_receipt.clone()),
            trust.consume_verified(first_receipt.clone()),
        );
        assert_ne!(
            consume_a.is_ok(),
            consume_b.is_ok(),
            "concurrent challenge consumption must commit exactly one receipt"
        );
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM eghil_runtime_fleet_host_attestations WHERE authority_key=$1 AND node_id=$2 AND challenge_id=$3",
        ).bind(&authority).bind(node).bind(first_challenge.challenge_id)
            .fetch_one(&platform_pool).await.unwrap();
        assert_eq!(
            receipt_count, 1,
            "exactly one immutable receipt row must exist after duplicate concurrent consume"
        );
        let stored_receipt = trust.read_latest(&authority, node).await.unwrap().unwrap();
        assert_eq!(
            stored_receipt.provider_evidence, first_receipt.provider_evidence,
            "KF21 provider statement, signature and provenance must round-trip through PostgreSQL"
        );

        let key_agent_url = std::env::var("KF23_KEY_AGENT_POSTGRES_URL").unwrap();
        let key_agent_pool = PgPoolOptions::new()
            .max_connections(8)
            .connect(&key_agent_url)
            .await
            .unwrap();
        #[cfg(feature = "kf23-key-agent-postgres")]
        exercise_kf23_pg_database_invariants(
            &trust_pool,
            &key_agent_pool,
            &platform_pool,
            &authority,
            node,
            &first_receipt,
            &first,
            first_challenge.challenge_id,
        )
        .await;
        key_agent_pool.close().await;

        // A policy rotation invalidates an outstanding challenge and its otherwise well-formed receipt.
        let outstanding = challenge(&authority, node, 1, &trust_policy);
        trust.issue_challenge(outstanding.clone()).await.unwrap();
        let stale_policy_receipt = valid_receipt(&outstanding, &trust_policy, &first);
        let mut rotated_policy = trust_policy.clone();
        rotated_policy.operation_id = Uuid::new_v4();
        rotated_policy.policy_epoch = 2;
        rotated_policy.trust_root_sha256 = "d".repeat(64);
        rotated_policy.identity_provider_root_sha256 = "e".repeat(64);
        trust
            .write_policy(rotated_policy.clone(), Some(1))
            .await
            .unwrap();
        assert!(
            trust.consume_verified(stale_policy_receipt).await.is_err(),
            "challenge created under previous policy roots must not be consumed"
        );
        assert!(
            trust
                .issue_challenge(challenge(&authority, node, 1, &trust_policy))
                .await
                .is_err(),
            "stale trust policy epoch must not issue a challenge"
        );

        let second = binding(&authority, node, 2);
        trust
            .write_expected_host_identity(second.clone(), Some(1))
            .await
            .unwrap();
        assert_eq!(
            trust
                .read_expected_host_identity(&authority, node)
                .await
                .unwrap(),
            Some(second)
        );
        assert!(
            trust
                .issue_challenge(challenge(&authority, node, 1, &rotated_policy))
                .await
                .is_err(),
            "stale identity epoch must not issue a challenge"
        );
        trust_pool.close().await;
        platform_pool.close().await;
    }
}

#[cfg(feature = "mysql")]
mod mysql_tests {
    use super::*;
    #[cfg(feature = "kf23-key-agent-mysql")]
    use adapters::database::mysql::MySqlHpkeKeyAgentStore;
    use adapters::database::mysql::{
        MySqlPool, MySqlPoolOptions, MySqlRuntimeFleetTrustLedger,
        MySqlRuntimeServingFleetAuthority,
    };
    #[cfg(feature = "kf23-key-agent-mysql")]
    use eghil_contracts::key_agent::{
        ArtifactHpkeKeyLifecycleAdmin, ArtifactKeyAgentAudit, ArtifactKeyAgentGrantRegistrar,
        ArtifactReleaseCapabilityClaimsV1, HpkeKeyLifecycleCommand, HpkeKeyLifecycleMutation,
        KeyAgentAuditEvent, KeyAgentAuditOutcome, KeyAgentPeerIdentityResolver,
        KF23_KEY_AGENT_AUDIENCE, KF23_KEY_AGENT_CAPABILITY_SCHEMA, KF23_KEY_AGENT_HPKE_SUITE,
    };
    use sqlx::Row;

    async fn provision_kf23_mysql_agent(pool: &MySqlPool, database: &str, password: &str) {
        assert!(
            !password.is_empty()
                && password
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
            "test password must be a simple secret-manager supplied token"
        );
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let sql =
            std::fs::read_to_string(root.join("database/provisioning/mysql_kf23_key_agent.sql"))
                .unwrap()
                .replace("YOUR_DB", database)
                .replace("<INJECT_FROM_SECRET_MANAGER>", password);
        for statement in sql.split(';') {
            let executable = statement
                .lines()
                .filter(|line| !line.trim_start().starts_with("--"))
                .collect::<Vec<_>>()
                .join("\n");
            let executable = executable.trim();
            if executable.is_empty() {
                continue;
            }
            sqlx::query(executable).execute(pool).await.unwrap_or_else(|e| {
                panic!("failed to apply KF23 test key-agent provisioning statement: {e}; statement={executable}")
            });
        }
        let rotate_test_credential =
            format!("ALTER USER 'eghil_key_agent'@'%' IDENTIFIED BY '{password}'");
        sqlx::query(&rotate_test_credential)
            .execute(pool)
            .await
            .unwrap();
    }

    #[cfg(feature = "kf23-key-agent-mysql")]
    fn kf23_claims(
        challenge_id: Uuid,
        attestation_id: Uuid,
        identity: &RuntimeFleetExpectedHostIdentityBinding,
    ) -> ArtifactReleaseCapabilityClaimsV1 {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        ArtifactReleaseCapabilityClaimsV1 {
            schema: KF23_KEY_AGENT_CAPABILITY_SCHEMA.to_owned(),
            issuer: "kf23-test-release-authority".to_owned(),
            audience: KF23_KEY_AGENT_AUDIENCE.to_owned(),
            jti: format!("jti:{}", Uuid::new_v4()),
            grant_id: format!("grant:{}", Uuid::new_v4()),
            challenge_id: challenge_id.to_string(),
            host_identity_sha256: identity.host_identity_sha256.clone(),
            client_certificate_sha256: "f".repeat(64),
            evidence_receipt_id: attestation_id.to_string(),
            tenant_id: "tenant-kf23-test".to_owned(),
            artifact_id: "artifact-kf23-test".to_owned(),
            release_id: "release-kf23-test".to_owned(),
            recipient_key_id: "recipient-kf23-test".to_owned(),
            recipient_public_key_sha256: "e".repeat(64),
            envelope_sha256: digest(b"kf23-test-hpke-envelope"),
            aad_sha256: digest(b"kf23-test-aad-context"),
            runtime_generation: 1,
            fencing_token: 1,
            policy_epoch: 1,
            issued_at_unix_seconds: now,
            expires_at_unix_seconds: now + 120,
            single_use: true,
            hpke_suite: KF23_KEY_AGENT_HPKE_SUITE.to_owned(),
            hpke_mode: "base".to_owned(),
        }
    }

    #[cfg(feature = "kf23-key-agent-mysql")]
    async fn mysql_insert_kf23_enrollment(
        trust: &MySqlPool,
        authority: &str,
        node: &str,
        identity: &RuntimeFleetExpectedHostIdentityBinding,
        claims: &ArtifactReleaseCapabilityClaimsV1,
    ) {
        sqlx::query(
            "INSERT INTO eghil_runtime_hpke_peer_certificates (authority_key,node_id,certificate_sha256,host_identity_sha256,certificate_epoch,status,not_before,not_after) VALUES (?,?,?,?,1,'active',DATE_SUB(UTC_TIMESTAMP(6),INTERVAL 1 MINUTE),DATE_ADD(UTC_TIMESTAMP(6),INTERVAL 10 MINUTE))"
        ).bind(authority).bind(node).bind(&claims.client_certificate_sha256)
            .bind(&identity.host_identity_sha256).execute(trust).await.unwrap();
        sqlx::query(
            "INSERT INTO eghil_runtime_hpke_recipient_keys (authority_key,node_id,recipient_key_id,public_key_sha256,key_epoch,status,not_before,not_after) VALUES (?,?,?,?,1,'active',DATE_SUB(UTC_TIMESTAMP(6),INTERVAL 1 MINUTE),DATE_ADD(UTC_TIMESTAMP(6),INTERVAL 10 MINUTE))"
        ).bind(authority).bind(node).bind(&claims.recipient_key_id)
            .bind(&claims.recipient_public_key_sha256).execute(trust).await.unwrap();
    }

    #[cfg(feature = "kf23-key-agent-mysql")]
    async fn mysql_try_consume(
        pool: &MySqlPool,
        claims: &ArtifactReleaseCapabilityClaimsV1,
        expected_digest: &str,
    ) -> bool {
        let mut tx = pool.begin().await.unwrap();
        let row = sqlx::query("SELECT claims_sha256,consumed_at,expires_at>UTC_TIMESTAMP(6) AS live FROM eghil_runtime_hpke_key_agent_grants WHERE jti=? FOR UPDATE")
            .bind(&claims.jti).fetch_optional(&mut *tx).await.unwrap();
        let Some(row) = row else {
            let _ = tx.rollback().await;
            return false;
        };
        let stored: String = row.try_get("claims_sha256").unwrap();
        let consumed: Option<time::OffsetDateTime> = row.try_get("consumed_at").unwrap();
        let live: bool = row.try_get("live").unwrap();
        if stored != expected_digest || consumed.is_some() || !live {
            let _ = tx.rollback().await;
            return false;
        }
        let updated = sqlx::query("UPDATE eghil_runtime_hpke_key_agent_grants SET consumed_at=UTC_TIMESTAMP(6) WHERE jti=? AND consumed_at IS NULL AND expires_at>UTC_TIMESTAMP(6)")
            .bind(&claims.jti).execute(&mut *tx).await;
        if !matches!(updated, Ok(ref result) if result.rows_affected() == 1) {
            let _ = tx.rollback().await;
            return false;
        }
        let audit = sqlx::query(
            "INSERT INTO eghil_runtime_hpke_key_agent_audit (event_id,outcome,jti,grant_id,challenge_id,attestation_id,authority_key,node_id,host_identity_sha256,client_certificate_sha256,tenant_id,artifact_id,release_id,recipient_key_id,recipient_public_key_sha256,envelope_sha256,aad_sha256,runtime_generation,fencing_token,policy_epoch) SELECT UUID_TO_BIN(?),'authorization_consumed',g.jti,g.grant_id,g.challenge_id,g.attestation_id,g.authority_key,g.node_id,g.host_identity_sha256,g.client_certificate_sha256,g.tenant_id,g.artifact_id,g.release_id,g.recipient_key_id,g.recipient_public_key_sha256,g.envelope_sha256,g.aad_sha256,g.runtime_generation,g.fencing_token,g.policy_epoch FROM eghil_runtime_hpke_key_agent_grants g WHERE g.jti=? AND g.consumed_at IS NOT NULL"
        ).bind(Uuid::new_v4().to_string()).bind(&claims.jti).execute(&mut *tx).await;
        if !matches!(audit, Ok(ref result) if result.rows_affected() == 1) {
            let _ = tx.rollback().await;
            return false;
        }
        tx.commit().await.is_ok()
    }

    #[cfg(feature = "kf23-key-agent-mysql")]
    async fn exercise_kf23_mysql_database_invariants(
        trust: &MySqlPool,
        agent: &MySqlPool,
        observer: &MySqlPool,
        authority: &str,
        node: &str,
        receipt: &RuntimeFleetHostAttestationReceipt,
        identity: &RuntimeFleetExpectedHostIdentityBinding,
        challenge_id: Uuid,
    ) {
        let claims = kf23_claims(challenge_id, receipt.attestation_id, identity);
        mysql_insert_kf23_enrollment(trust, authority, node, identity, &claims).await;
        let issuer = MySqlHpkeKeyAgentStore::new(trust.clone(), agent.clone());
        assert_eq!(
            issuer
                .resolve_active_host(&claims.client_certificate_sha256)
                .await
                .unwrap(),
            identity.host_identity_sha256,
            "a TLS-verified certificate must resolve only to its current enrolled host identity",
        );
        assert!(
            issuer.resolve_active_host(&"d".repeat(64)).await.is_err(),
            "an unenrolled certificate digest must not resolve"
        );
        assert!(
            issuer.resolve_active_host(&"F".repeat(64)).await.is_err(),
            "non-canonical uppercase certificate digests must fail closed"
        );
        let competing_issuer = MySqlHpkeKeyAgentStore::new(trust.clone(), agent.clone());
        let mut competing_claims = claims.clone();
        competing_claims.jti = format!("jti:{}", Uuid::new_v4());
        competing_claims.grant_id = format!("grant:{}", Uuid::new_v4());
        let competing_now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        competing_claims.issued_at_unix_seconds = competing_now;
        competing_claims.expires_at_unix_seconds = competing_now + 120;
        // Two independent issuer instances race to reserve one KF20 challenge.
        // The unique challenge constraint chooses one canonical claims snapshot;
        // the losing issuer must reconcile that exact winner, not mint another.
        let (first_result, competing_result) = tokio::join!(
            issuer.register_issued_grant(&claims),
            competing_issuer.register_issued_grant(&competing_claims),
        );
        let first_registration = first_result.unwrap();
        let competing_registration = competing_result.unwrap();
        assert_eq!(
            first_registration, competing_registration,
            "concurrent issuers must converge on exactly one canonical reservation"
        );
        let claims = first_registration;
        // Simulate issuer process restart after COMMIT but before the response
        // reached the caller. Challenge-id idempotency must recover the exact
        // original claim snapshot, not mint a second grant.
        let mut retry_claims = claims.clone();
        retry_claims.jti = format!("jti:{}", Uuid::new_v4());
        retry_claims.grant_id = format!("grant:{}", Uuid::new_v4());
        let retry_now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        retry_claims.issued_at_unix_seconds = retry_now;
        retry_claims.expires_at_unix_seconds = retry_now + 120;
        drop(issuer);
        let restarted_issuer = MySqlHpkeKeyAgentStore::new(trust.clone(), agent.clone());
        let recovered = restarted_issuer
            .register_issued_grant(&retry_claims)
            .await
            .unwrap();
        assert_eq!(
            recovered, claims,
            "uncertain-commit retry must re-use the exact persisted claims"
        );
        let mut conflicting_retry = retry_claims.clone();
        conflicting_retry.envelope_sha256 = digest(b"different-envelope-must-not-reuse-challenge");
        assert!(
            restarted_issuer
                .register_issued_grant(&conflicting_retry)
                .await
                .is_err(),
            "same challenge with a different envelope intent must be rejected"
        );
        let canonical: Vec<u8> = sqlx::query_scalar(
            "SELECT claims_canonical_json FROM eghil_runtime_hpke_key_agent_grants WHERE challenge_id=UUID_TO_BIN(?)"
        ).bind(challenge_id.to_string()).fetch_one(trust).await.unwrap();
        assert_eq!(canonical, serde_json::to_vec(&claims).unwrap());
        let rows: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM eghil_runtime_hpke_key_agent_grants WHERE challenge_id=UUID_TO_BIN(?)"
        ).bind(challenge_id.to_string()).fetch_one(trust).await.unwrap();
        assert_eq!(
            rows, 1,
            "recovery must never create a second grant for the same challenge"
        );
        let expected_digest = digest(&serde_json::to_vec(&claims).unwrap());
        let role: String = sqlx::query_scalar("SELECT SUBSTRING_INDEX(CURRENT_USER(), '@', 1)")
            .fetch_one(agent)
            .await
            .unwrap();
        assert_eq!(role, "eghil_key_agent");
        let database: String = sqlx::query_scalar("SELECT DATABASE()")
            .fetch_one(agent)
            .await
            .unwrap();
        let consume_column: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM information_schema.COLUMN_PRIVILEGES WHERE TABLE_SCHEMA=? AND TABLE_NAME='eghil_runtime_hpke_key_agent_grants' AND COLUMN_NAME='consumed_at' AND PRIVILEGE_TYPE='UPDATE' AND GRANTEE=CONCAT(QUOTE(SUBSTRING_INDEX(CURRENT_USER(), '@', 1)), '@', QUOTE(SUBSTRING_INDEX(CURRENT_USER(), '@', -1)))")
            .bind(&database).fetch_one(agent).await.unwrap();
        let claims_column: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM information_schema.COLUMN_PRIVILEGES WHERE TABLE_SCHEMA=? AND TABLE_NAME='eghil_runtime_hpke_key_agent_grants' AND COLUMN_NAME='claims_sha256' AND PRIVILEGE_TYPE='UPDATE' AND GRANTEE=CONCAT(QUOTE(SUBSTRING_INDEX(CURRENT_USER(), '@', 1)), '@', QUOTE(SUBSTRING_INDEX(CURRENT_USER(), '@', -1)))")
            .bind(&database).fetch_one(agent).await.unwrap();
        let grant_insert: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM information_schema.TABLE_PRIVILEGES WHERE TABLE_SCHEMA=? AND TABLE_NAME='eghil_runtime_hpke_key_agent_grants' AND PRIVILEGE_TYPE='INSERT' AND GRANTEE=CONCAT(QUOTE(SUBSTRING_INDEX(CURRENT_USER(), '@', 1)), '@', QUOTE(SUBSTRING_INDEX(CURRENT_USER(), '@', -1)))")
            .bind(&database).fetch_one(agent).await.unwrap();
        let challenge_nonce: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM information_schema.COLUMN_PRIVILEGES WHERE TABLE_SCHEMA=? AND TABLE_NAME='eghil_runtime_fleet_attestation_challenges' AND COLUMN_NAME='nonce' AND PRIVILEGE_TYPE='SELECT' AND GRANTEE=CONCAT(QUOTE(SUBSTRING_INDEX(CURRENT_USER(), '@', 1)), '@', QUOTE(SUBSTRING_INDEX(CURRENT_USER(), '@', -1)))")
            .bind(&database).fetch_one(agent).await.unwrap();
        assert!(consume_column > 0 && claims_column == 0 && grant_insert == 0 && challenge_nonce == 0,
            "MySQL key-agent must only update consumed_at and must not issue grants or read challenge nonce");

        let mut tx = agent.begin().await.unwrap();
        sqlx::query("SELECT jti FROM eghil_runtime_hpke_key_agent_grants WHERE jti=? FOR UPDATE")
            .bind(&claims.jti)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        sqlx::query("UPDATE eghil_runtime_hpke_key_agent_grants SET consumed_at=UTC_TIMESTAMP(6) WHERE jti=? AND consumed_at IS NULL")
            .bind(&claims.jti).execute(&mut *tx).await.unwrap();
        let rejected_audit = sqlx::query(
            "INSERT INTO eghil_runtime_hpke_key_agent_audit (event_id,outcome,jti,grant_id,challenge_id,attestation_id,authority_key,node_id,host_identity_sha256,client_certificate_sha256,tenant_id,artifact_id,release_id,recipient_key_id,recipient_public_key_sha256,envelope_sha256,aad_sha256,runtime_generation,fencing_token,policy_epoch) SELECT UUID_TO_BIN(?),'invalid_outcome',g.jti,g.grant_id,g.challenge_id,g.attestation_id,g.authority_key,g.node_id,g.host_identity_sha256,g.client_certificate_sha256,g.tenant_id,g.artifact_id,g.release_id,g.recipient_key_id,g.recipient_public_key_sha256,g.envelope_sha256,g.aad_sha256,g.runtime_generation,g.fencing_token,g.policy_epoch FROM eghil_runtime_hpke_key_agent_grants g WHERE g.jti=? AND g.consumed_at IS NOT NULL"
        ).bind(Uuid::new_v4().to_string()).bind(&claims.jti).execute(&mut *tx).await;
        assert!(
            rejected_audit.is_err(),
            "invalid audit outcome must be rejected by the real MySQL migration constraint"
        );
        tx.rollback().await.unwrap();
        let consumed_after_rollback: Option<time::OffsetDateTime> = sqlx::query_scalar(
            "SELECT consumed_at FROM eghil_runtime_hpke_key_agent_grants WHERE jti=?",
        )
        .bind(&claims.jti)
        .fetch_one(agent)
        .await
        .unwrap();
        let audit_after_rollback: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM eghil_runtime_hpke_key_agent_audit WHERE jti=?",
        )
        .bind(&claims.jti)
        .fetch_one(observer)
        .await
        .unwrap();
        assert!(
            consumed_after_rollback.is_none() && audit_after_rollback == 0,
            "failed audit must roll back grant consumption and leave no audit row"
        );

        let (first, second) = tokio::join!(
            mysql_try_consume(agent, &claims, &expected_digest),
            mysql_try_consume(agent, &claims, &expected_digest),
        );
        assert_ne!(
            first, second,
            "exactly one concurrent transaction may consume a grant"
        );
        let consumed: Option<time::OffsetDateTime> = sqlx::query_scalar(
            "SELECT consumed_at FROM eghil_runtime_hpke_key_agent_grants WHERE jti=?",
        )
        .bind(&claims.jti)
        .fetch_one(agent)
        .await
        .unwrap();
        let authorization_audits: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM eghil_runtime_hpke_key_agent_audit WHERE jti=? AND outcome='authorization_consumed'")
            .bind(&claims.jti).fetch_one(observer).await.unwrap();
        assert!(
            consumed.is_some() && authorization_audits == 1,
            "one winner must atomically commit one consumed state and one authorization audit"
        );
        assert!(
            restarted_issuer
                .register_issued_grant(&retry_claims)
                .await
                .is_err(),
            "an already consumed grant must never be resurrected by issuer reconciliation"
        );

        let terminal = sqlx::query(
            "INSERT INTO eghil_runtime_hpke_key_agent_audit (event_id,outcome,jti,grant_id,challenge_id,attestation_id,authority_key,node_id,host_identity_sha256,client_certificate_sha256,tenant_id,artifact_id,release_id,recipient_key_id,recipient_public_key_sha256,envelope_sha256,aad_sha256,runtime_generation,fencing_token,policy_epoch) SELECT UUID_TO_BIN(?),'decryption_succeeded',g.jti,g.grant_id,g.challenge_id,g.attestation_id,g.authority_key,g.node_id,g.host_identity_sha256,g.client_certificate_sha256,g.tenant_id,g.artifact_id,g.release_id,g.recipient_key_id,g.recipient_public_key_sha256,g.envelope_sha256,g.aad_sha256,g.runtime_generation,g.fencing_token,g.policy_epoch FROM eghil_runtime_hpke_key_agent_grants g WHERE g.jti=? AND g.consumed_at IS NOT NULL"
        ).bind(Uuid::new_v4().to_string()).bind(&claims.jti).execute(agent).await.unwrap();
        assert_eq!(terminal.rows_affected(), 1);
        let second_terminal = sqlx::query(
            "INSERT INTO eghil_runtime_hpke_key_agent_audit (event_id,outcome,jti,grant_id,challenge_id,attestation_id,authority_key,node_id,host_identity_sha256,client_certificate_sha256,tenant_id,artifact_id,release_id,recipient_key_id,recipient_public_key_sha256,envelope_sha256,aad_sha256,runtime_generation,fencing_token,policy_epoch) SELECT UUID_TO_BIN(?),'decryption_rejected',g.jti,g.grant_id,g.challenge_id,g.attestation_id,g.authority_key,g.node_id,g.host_identity_sha256,g.client_certificate_sha256,g.tenant_id,g.artifact_id,g.release_id,g.recipient_key_id,g.recipient_public_key_sha256,g.envelope_sha256,g.aad_sha256,g.runtime_generation,g.fencing_token,g.policy_epoch FROM eghil_runtime_hpke_key_agent_grants g WHERE g.jti=? AND g.consumed_at IS NOT NULL"
        ).bind(Uuid::new_v4().to_string()).bind(&claims.jti).execute(agent).await;
        assert!(
            second_terminal.is_err(),
            "only one terminal decryption outcome may be committed"
        );

        // MySQL credential epochs are enforced through transactional counter
        // rows, not reads from the table being inserted by a trigger.
        let lifecycle = MySqlHpkeKeyAgentStore::new(trust.clone(), agent.clone());
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let rotate_recipient = HpkeKeyLifecycleCommand {
            authority_key: authority.to_owned(),
            node_id: node.to_owned(),
            actor_id: "kf23-test-operator".to_owned(),
            reason_code: "scheduled_rotation".to_owned(),
            correlation_id: Uuid::new_v4(),
            mutation: HpkeKeyLifecycleMutation::RotateRecipientKey {
                current_recipient_key_id: claims.recipient_key_id.clone(),
                expected_epoch: 1,
                new_recipient_key_id: "recipient-kf23-rotated".to_owned(),
                new_public_key_sha256: "9".repeat(64),
                not_before_unix_seconds: now.saturating_sub(10),
                not_after_unix_seconds: now + 600,
            },
        };
        let rotated_recipient = lifecycle.apply(&rotate_recipient).await.unwrap();
        assert_eq!(
            (rotated_recipient.action, rotated_recipient.epoch),
            ("rotated", 2)
        );
        assert_eq!(
            lifecycle.apply(&rotate_recipient).await.unwrap().event_id,
            rotated_recipient.event_id
        );
        let mut conflicting_correlation = rotate_recipient.clone();
        conflicting_correlation.reason_code = "emergency_rotation".to_owned();
        assert!(lifecycle.apply(&conflicting_correlation).await.is_err());

        let revoke_recipient = HpkeKeyLifecycleCommand {
            authority_key: authority.to_owned(),
            node_id: node.to_owned(),
            actor_id: "kf23-test-operator".to_owned(),
            reason_code: "suspected_compromise".to_owned(),
            correlation_id: Uuid::new_v4(),
            mutation: HpkeKeyLifecycleMutation::RevokeRecipientKey {
                recipient_key_id: "recipient-kf23-rotated".to_owned(),
                expected_epoch: 2,
            },
        };
        let revoked_recipient = lifecycle.apply(&revoke_recipient).await.unwrap();
        assert_eq!(
            (revoked_recipient.action, revoked_recipient.epoch),
            ("revoked", 2)
        );
        assert_eq!(
            lifecycle.apply(&revoke_recipient).await.unwrap().event_id,
            revoked_recipient.event_id
        );

        let rotate_certificate = HpkeKeyLifecycleCommand {
            authority_key: authority.to_owned(),
            node_id: node.to_owned(),
            actor_id: "kf23-test-operator".to_owned(),
            reason_code: "scheduled_rotation".to_owned(),
            correlation_id: Uuid::new_v4(),
            mutation: HpkeKeyLifecycleMutation::RotatePeerCertificate {
                current_certificate_sha256: claims.client_certificate_sha256.clone(),
                expected_epoch: 1,
                new_certificate_sha256: "8".repeat(64),
                host_identity_sha256: identity.host_identity_sha256.clone(),
                not_before_unix_seconds: now.saturating_sub(10),
                not_after_unix_seconds: now + 600,
            },
        };
        let rotated_certificate = lifecycle.apply(&rotate_certificate).await.unwrap();
        assert_eq!(
            (rotated_certificate.action, rotated_certificate.epoch),
            ("rotated", 2)
        );
        assert_eq!(
            restarted_issuer
                .resolve_active_host(&"8".repeat(64))
                .await
                .unwrap(),
            identity.host_identity_sha256,
            "newly rotated active certificate must resolve to the same current host identity"
        );
        assert!(
            restarted_issuer
                .resolve_active_host(&claims.client_certificate_sha256)
                .await
                .is_err(),
            "retired predecessor certificate must no longer resolve after rotation"
        );
        let revoke_certificate = HpkeKeyLifecycleCommand {
            authority_key: authority.to_owned(),
            node_id: node.to_owned(),
            actor_id: "kf23-test-operator".to_owned(),
            reason_code: "suspected_compromise".to_owned(),
            correlation_id: Uuid::new_v4(),
            mutation: HpkeKeyLifecycleMutation::RevokePeerCertificate {
                certificate_sha256: "8".repeat(64),
                expected_epoch: 2,
            },
        };
        let revoked_certificate = lifecycle.apply(&revoke_certificate).await.unwrap();
        assert_eq!(
            (revoked_certificate.action, revoked_certificate.epoch),
            ("revoked", 2)
        );
        assert!(
            restarted_issuer
                .resolve_active_host(&claims.client_certificate_sha256)
                .await
                .is_err(),
            "a rotated certificate must stop resolving immediately"
        );
        assert!(
            restarted_issuer
                .resolve_active_host(&"8".repeat(64))
                .await
                .is_err(),
            "a revoked certificate must stop resolving immediately"
        );
        let post_revocation_success = KeyAgentAuditEvent {
            outcome: KeyAgentAuditOutcome::DecryptionSucceeded,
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
        };
        assert!(
            lifecycle
                .record_success_if_current(&claims, post_revocation_success)
                .await
                .is_err(),
            "the DEK success finalizer must re-check current certificate/key state after HPKE open"
        );
        assert!(
            lifecycle
                .apply(&HpkeKeyLifecycleCommand {
                    authority_key: authority.to_owned(),
                    node_id: node.to_owned(),
                    actor_id: "kf23-test-operator".to_owned(),
                    reason_code: "stale_epoch_attempt".to_owned(),
                    correlation_id: Uuid::new_v4(),
                    mutation: HpkeKeyLifecycleMutation::RevokeRecipientKey {
                        recipient_key_id: claims.recipient_key_id.clone(),
                        expected_epoch: 1,
                    },
                })
                .await
                .is_err(),
            "retired credential cannot be revoked through a stale epoch"
        );

        let lifecycle_events: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM eghil_runtime_hpke_key_lifecycle_events WHERE authority_key=? AND node_id=?",
        ).bind(authority).bind(node).fetch_one(trust).await.unwrap();
        assert_eq!(lifecycle_events, 4);
        let recipient_counter: i64 = sqlx::query_scalar(
            "SELECT last_epoch FROM eghil_runtime_hpke_credential_epoch_counters WHERE authority_key=? AND node_id=? AND credential_kind='recipient_key'",
        ).bind(authority).bind(node).fetch_one(trust).await.unwrap();
        let certificate_counter: i64 = sqlx::query_scalar(
            "SELECT last_epoch FROM eghil_runtime_hpke_credential_epoch_counters WHERE authority_key=? AND node_id=? AND credential_kind='peer_certificate'",
        ).bind(authority).bind(node).fetch_one(trust).await.unwrap();
        assert_eq!((recipient_counter, certificate_counter), (2, 2));
    }

    #[tokio::test]
    #[ignore = "requires isolated migrated MySQL and separate platform/verifier principals"]
    async fn mysql_kf20_policy_identity_epoch_and_single_use_challenge() {
        let migration_url = std::env::var("KF20_MIGRATIONS_MYSQL_URL").unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let migration_pool = MySqlPoolOptions::new()
            .max_connections(4)
            .connect(&migration_url)
            .await
            .unwrap();
        adapters::database::mysql::run_migrations(&migration_pool, &root)
            .await
            .unwrap();
        provision_mysql_test_principals(&migration_pool).await;
        let database: String = sqlx::query_scalar("SELECT DATABASE()")
            .fetch_one(&migration_pool)
            .await
            .unwrap();
        let platform_insert_grants: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.TABLE_PRIVILEGES WHERE TABLE_SCHEMA=? AND TABLE_NAME='eghil_runtime_fleet_host_attestations' AND PRIVILEGE_TYPE='INSERT' AND GRANTEE=?",
        ).bind(&database).bind("'eghil_platform'@'%'").fetch_one(&migration_pool).await.unwrap();
        let platform_update_policy_grants: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.TABLE_PRIVILEGES WHERE TABLE_SCHEMA=? AND TABLE_NAME='eghil_runtime_fleet_trust_policies' AND PRIVILEGE_TYPE='UPDATE' AND GRANTEE=?",
        ).bind(&database).bind("'eghil_platform'@'%'").fetch_one(&migration_pool).await.unwrap();
        let platform_challenge_select_grants: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.TABLE_PRIVILEGES WHERE TABLE_SCHEMA=? AND TABLE_NAME='eghil_runtime_fleet_attestation_challenges' AND PRIVILEGE_TYPE='SELECT' AND GRANTEE=?",
        ).bind(&database).bind("'eghil_platform'@'%'").fetch_one(&migration_pool).await.unwrap();
        let verifier_insert_grants: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.TABLE_PRIVILEGES WHERE TABLE_SCHEMA=? AND TABLE_NAME='eghil_runtime_fleet_host_attestations' AND PRIVILEGE_TYPE='INSERT' AND GRANTEE=?",
        ).bind(&database).bind("'eghil_trust_verifier'@'%'").fetch_one(&migration_pool).await.unwrap();
        assert_eq!(
            platform_insert_grants, 0,
            "ordinary platform principal must not insert host-attestation receipts"
        );
        assert_eq!(
            platform_update_policy_grants, 0,
            "ordinary platform principal must not rotate fleet trust policy"
        );
        assert_eq!(
            platform_challenge_select_grants, 0,
            "ordinary platform principal must not access single-use challenges"
        );
        assert!(
            verifier_insert_grants > 0,
            "dedicated verifier principal must append verified host-attestation receipts"
        );

        let key_agent_password = std::env::var("KF23_KEY_AGENT_MYSQL_PASSWORD").unwrap();
        provision_kf23_mysql_agent(&migration_pool, &database, &key_agent_password).await;
        migration_pool.close().await;

        let platform_url = std::env::var("MYSQL_URL").unwrap();
        let platform_pool = MySqlPoolOptions::new()
            .max_connections(8)
            .connect(&platform_url)
            .await
            .unwrap();
        let trust_url = std::env::var("KF20_TRUST_MYSQL_URL").unwrap();
        let trust_pool = MySqlPoolOptions::new()
            .max_connections(8)
            .connect(&trust_url)
            .await
            .unwrap();
        let fleet = MySqlRuntimeServingFleetAuthority::new(platform_pool.clone());
        let trust = MySqlRuntimeFleetTrustLedger::new(trust_pool.clone());
        let authority = format!("kf20-mysql:{}", Uuid::new_v4());
        let node = "host-01";
        fleet
            .transition(expected_member(&authority, node))
            .await
            .unwrap();
        let trust_policy = policy(&authority);
        trust
            .write_policy(trust_policy.clone(), None)
            .await
            .unwrap();

        let first = binding(&authority, node, 1);
        trust
            .write_expected_host_identity(first.clone(), None)
            .await
            .unwrap();
        assert_eq!(
            trust
                .read_expected_host_identity(&authority, node)
                .await
                .unwrap(),
            Some(first.clone())
        );

        let first_challenge = challenge(&authority, node, 1, &trust_policy);
        trust
            .issue_challenge(first_challenge.clone())
            .await
            .unwrap();
        assert_eq!(
            trust
                .read_challenge(&authority, node, first_challenge.challenge_id)
                .await
                .unwrap(),
            Some(first_challenge.clone())
        );
        let first_receipt = valid_receipt(&first_challenge, &trust_policy, &first);
        let (consume_a, consume_b) = tokio::join!(
            trust.consume_verified(first_receipt.clone()),
            trust.consume_verified(first_receipt.clone()),
        );
        assert_ne!(
            consume_a.is_ok(),
            consume_b.is_ok(),
            "concurrent challenge consumption must commit exactly one receipt"
        );
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM eghil_runtime_fleet_host_attestations WHERE authority_key=? AND node_id=? AND challenge_id=?",
        ).bind(&authority).bind(node).bind(first_challenge.challenge_id)
            .fetch_one(&platform_pool).await.unwrap();
        assert_eq!(
            receipt_count, 1,
            "exactly one immutable receipt row must exist after duplicate concurrent consume"
        );
        let stored_receipt = trust.read_latest(&authority, node).await.unwrap().unwrap();
        assert_eq!(
            stored_receipt.provider_evidence, first_receipt.provider_evidence,
            "KF21 provider statement, signature and provenance must round-trip through MySQL"
        );

        let key_agent_url = std::env::var("KF23_KEY_AGENT_MYSQL_URL").unwrap();
        let key_agent_pool = MySqlPoolOptions::new()
            .max_connections(8)
            .connect(&key_agent_url)
            .await
            .unwrap();
        #[cfg(feature = "kf23-key-agent-mysql")]
        exercise_kf23_mysql_database_invariants(
            &trust_pool,
            &key_agent_pool,
            &platform_pool,
            &authority,
            node,
            &first_receipt,
            &first,
            first_challenge.challenge_id,
        )
        .await;
        key_agent_pool.close().await;

        // A policy rotation invalidates an outstanding challenge and its otherwise well-formed receipt.
        let outstanding = challenge(&authority, node, 1, &trust_policy);
        trust.issue_challenge(outstanding.clone()).await.unwrap();
        let stale_policy_receipt = valid_receipt(&outstanding, &trust_policy, &first);
        let mut rotated_policy = trust_policy.clone();
        rotated_policy.operation_id = Uuid::new_v4();
        rotated_policy.policy_epoch = 2;
        rotated_policy.trust_root_sha256 = "d".repeat(64);
        rotated_policy.identity_provider_root_sha256 = "e".repeat(64);
        trust
            .write_policy(rotated_policy.clone(), Some(1))
            .await
            .unwrap();
        assert!(
            trust.consume_verified(stale_policy_receipt).await.is_err(),
            "challenge created under previous policy roots must not be consumed"
        );
        assert!(
            trust
                .issue_challenge(challenge(&authority, node, 1, &trust_policy))
                .await
                .is_err(),
            "stale trust policy epoch must not issue a challenge"
        );

        let second = binding(&authority, node, 2);
        trust
            .write_expected_host_identity(second.clone(), Some(1))
            .await
            .unwrap();
        assert_eq!(
            trust
                .read_expected_host_identity(&authority, node)
                .await
                .unwrap(),
            Some(second)
        );
        assert!(
            trust
                .issue_challenge(challenge(&authority, node, 1, &rotated_policy))
                .await
                .is_err(),
            "stale identity epoch must not issue a challenge"
        );
        trust_pool.close().await;
        platform_pool.close().await;
    }
}
