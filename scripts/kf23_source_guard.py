#!/usr/bin/env python3
"""Static source guard for the KF23 no-new-package implementation policy.

This script does not compile Rust or replace cargo test. It verifies repository
structure and selected security invariants against the supplied baseline.
"""
from __future__ import annotations

import argparse
import sys
import tomllib
from pathlib import Path


def fail(message: str) -> None:
    print(f"FAIL: {message}")
    raise SystemExit(1)


def cargo_manifests(root: Path) -> set[str]:
    return {
        path.relative_to(root).as_posix()
        for path in root.rglob("Cargo.toml")
        if ".git" not in path.parts and "target" not in path.parts
    }


def parse_toml_files(root: Path) -> int:
    count = 0
    for path in root.rglob("*.toml"):
        if ".git" in path.parts or "target" in path.parts:
            continue
        # These checked-in scaffolding templates intentionally contain
        # substitution tokens and are not directly parseable Cargo manifests.
        if "tooling" in path.parts and "eghil-templates" in path.parts:
            continue
        try:
            tomllib.loads(path.read_text(encoding="utf-8"))
        except Exception as exc:  # noqa: BLE001 - emit exact path and parser error
            fail(f"invalid TOML {path.relative_to(root)}: {exc}")
        count += 1
    return count


def read(root: Path, relative: str) -> str:
    path = root / relative
    if not path.is_file():
        fail(f"required source file missing: {relative}")
    return path.read_text(encoding="utf-8")


def mysql_sql_bind_counts(source: str) -> bool:
    import re
    for table, expected in (("eghil_runtime_hpke_key_agent_grants", 22), ("eghil_runtime_hpke_key_agent_audit", 34)):
        match = re.search(r'sqlx::query\(\s*"(INSERT INTO ' + table + r'[^"]*)"\s*\)(.*?)(?:\.execute\()', source, re.S)
        if not match:
            return False
        query, bound = match.group(1), match.group(2)
        if query.count("?") != expected or bound.count(".bind(") != expected:
            return False
    return True


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--baseline", type=Path, required=True)
    args = parser.parse_args()
    root = args.root.resolve()
    baseline = args.baseline.resolve()
    if not (root / "Cargo.toml").is_file() or not (baseline / "Cargo.toml").is_file():
        fail("root or baseline is not a EGHIL Cargo workspace")

    current_manifests = cargo_manifests(root)
    baseline_manifests = cargo_manifests(baseline)
    added_manifests = sorted(current_manifests - baseline_manifests)
    missing_manifests = sorted(baseline_manifests - current_manifests)
    if added_manifests or missing_manifests:
        fail(
            "Cargo package inventory changed; "
            f"added={added_manifests}, missing={missing_manifests}"
        )

    current_workspace = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]
    baseline_workspace = tomllib.loads((baseline / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]
    if current_workspace.get("members", []) != baseline_workspace.get("members", []):
        fail("Cargo workspace members changed; KF23 may not add a package or workspace member")

    current_lock = tomllib.loads(read(root, "Cargo.lock"))
    baseline_lock = tomllib.loads(read(baseline, "Cargo.lock"))
    current_locked_packages = {
        (package["name"], package["version"])
        for package in current_lock.get("package", [])
    }
    baseline_locked_packages = {
        (package["name"], package["version"])
        for package in baseline_lock.get("package", [])
    }
    if current_locked_packages != baseline_locked_packages:
        fail(
            "locked package/version inventory changed; "
            f"added={sorted(current_locked_packages - baseline_locked_packages)}, "
            f"removed={sorted(baseline_locked_packages - current_locked_packages)}"
        )

    parsed_toml = parse_toml_files(root)

    checks: list[tuple[str, bool]] = []
    router = read(root, "crates/runtime/src/routing/radix_router.rs")
    checks.extend([
        ("router catch-all has no Box::leak", "Box::leak" not in router),
        ("router exposes fallible insertion", "pub fn try_insert(" in router),
        ("router exposes explicit replacement", "pub fn try_replace(" in router),
    ])
    matcher = read(root, "crates/platform-services/src/routing/route_matcher.rs")
    checks.append(("legacy wildcard uses segment boundary", "suffix.starts_with('/')" in matcher))

    ingress = read(root, "crates/runtime/src/serving/http.rs")
    checks.extend([
        ("HTTP body byte cap configured", "max_body_bytes" in ingress),
        ("HTTP body deadline configured", "body_timeout_ms" in ingress and "tokio::time::timeout" in ingress),
        ("HTTP query duplicate pollution rejected", "Duplicate query parameter" in ingress),
        ("HTTP server errors propagated", "JoinHandle<Result<(), AppError>>" in ingress),
    ])
    normalizer = read(root, "crates/runtime/src/request/normalizer.rs")
    checks.append(("path normalizer rejects encoded separators and double encoding", "b'/' | b'\\\\' | b'%'" in normalizer))

    crypto = read(root, "platform/eghil-integrity/src/artifact/chunked_aead.rs")
    secure_buffer = read(root, "platform/eghil-integrity/src/artifact/secure_buffer.rs")
    checks.extend([
        ("artifact crypto uses AES-256-GCM", "Aes256Gcm" in crypto),
        ("artifact buffers are zeroized", "impl Drop for ArtifactKey" in secure_buffer and "impl Drop for ArtifactPlaintext" in secure_buffer),
        ("artifact key provider has no local key fallback", "no local fallback" in read(root, "platform/eghil-integrity/src/artifact/key_provider.rs")),
    ])
    release = read(root, "crates/release/src/manifest/release_manifest.rs")
    checks.append(("release manifest has schema v3", "RELEASE_MANIFEST_SCHEMA_V3" in release))
    control = read(root, "platform/eghil-runtime-control/src/secure_artifact.rs")
    checks.extend([
        ("key context validated before provider call", control.index("let aad = context.aad()") < control.index("key_provider.unwrap_data_key")),
        ("release request binds runtime generation", "pub runtime_generation: u64" in control),
        ("release grant binds evidence and fencing authority", "pub evidence_receipt_id: String" in control and "pub fencing_token: u64" in control),
        ("grant validates generation and fencing token", "self.runtime_generation != request.runtime_generation" in control and "self.fencing_token == 0" in control),
    ])
    hpke_agent = read(root, "platform/eghil-runtime-control/src/hpke_key_agent.rs")
    checks.extend([
        ("HPKE agent requests carry signed release capability", "signed_capability_b64" in hpke_agent and "grant_id" in hpke_agent),
        ("HPKE agent requests bind full envelope payload", "encapsulated_key_b64" in hpke_agent and "ciphertext_b64" in hpke_agent and "envelope_sha256" in hpke_agent),
        ("HPKE suite and base mode are pinned without negotiation", "DHKEM(X25519,HKDF-SHA256)/HKDF-SHA256/AES-128-GCM" in hpke_agent and 'const KF23_HPKE_MODE: &str = "base"' in hpke_agent),
        ("X25519 enc and HPKE ciphertext lengths are exact", "self.encapsulated_key.len() != 32" in control and "self.ciphertext.len() != 48" in control),
        ("key-agent TLS requires HTTPS and dedicated roots", ".https_only(true)" in hpke_agent and ".tls_built_in_root_certs(false)" in hpke_agent and ".add_root_certificate(trust_anchor)" in hpke_agent),
        ("key-agent TLS prevents credential forwarding", "Policy::none()" in hpke_agent and ".no_proxy()" in hpke_agent),
        ("mTLS PEM configuration is zeroized after use", "impl Drop for MtlsArtifactHpkeOpenerConfig" in hpke_agent and "client_identity_pem.zeroize()" in hpke_agent),
        ("key-agent diagnostics redact endpoint and client", '"endpoint", &"[REDACTED]"' in hpke_agent and '.field("client", &"[REDACTED]")' in hpke_agent),
        ("key-agent response is exactly one bounded DEK", "content_length() != Some(KEY_AGENT_DEK_BYTES as u64)" in hpke_agent and "saturating_add(chunk.len()) > KEY_AGENT_DEK_BYTES" in hpke_agent),
        ("key-agent output key staging is zeroizing", "Zeroizing::new(Vec::with_capacity(KEY_AGENT_DEK_BYTES))" in hpke_agent),
    ])
    host = read(root, "examples/eghil-host-demo/src/lib.rs")
    checks.append(("staging/prod plaintext WASM downgrade refused", "load_wasm_plugins_for_environment" in host and "refuses" in host))

    secure = read(root, "platform/eghil-runtime-control/src/secure_artifact.rs")
    key_agent_server = read(root, "platform/eghil-runtime-control/src/hpke_key_agent_server.rs")
    checks.extend([
        ("key-agent server core exported from existing package", "pub mod hpke_key_agent_server;" in read(root, "platform/eghil-runtime-control/src/lib.rs")),
        ("client and server share strict request DTO", "pub struct KeyAgentOpenRequestV1" in key_agent_server and "use crate::hpke_key_agent_server::KeyAgentOpenRequestV1" in hpke_agent),
        ("server rejects non-canonical request and capability JSON", "serde_json::to_vec(&request)" in key_agent_server and "serde_json::to_vec(&signed)" in key_agent_server),
        ("server verifies dedicated Ed25519 capability role", "KF23_KEY_AGENT_SIGNATURE_ROLE" in key_agent_server and ".is_authorized_for_role(" in key_agent_server and ".verify(&trust_root, &canonical_claims)" in key_agent_server),
        ("server startup rejects a role with no active trusted key", "has_usable_key_for_role(KF23_KEY_AGENT_SIGNATURE_ROLE)" in key_agent_server and "pub fn has_usable_key_for_role(" in read(root, "platform/eghil-integrity/src/signature.rs")),
        ("server capability binds exact issuer and audience", "claims.issuer != self.issuer" in key_agent_server and "claims.audience != KF23_KEY_AGENT_AUDIENCE" in key_agent_server),
        ("server binds signed capability to mTLS certificate and host", "claims.client_certificate_sha256 != peer.client_certificate_sha256" in key_agent_server and "claims.host_identity_sha256 != peer.host_identity_sha256" in key_agent_server),
        ("server binds AAD and canonical envelope digest", "aad_sha256 != claims.aad_sha256" in key_agent_server and "calculate_envelope_digest(" in key_agent_server),
        ("durable replay/fencing check precedes protected HPKE provider", "let peer_scope = peer.scope()?;" in key_agent_server and "consume_once(&peer_scope, &claims)" in key_agent_server and key_agent_server.index(".consume_once(&peer_scope, &claims)") < key_agent_server.index(".recipient_keys")),
        ("protected provider receives the bound recipient public-key digest", "recipient_public_key_sha256: &'a str" in key_agent_server and "&request.recipient_public_key_sha256" in key_agent_server),
        ("DEK is held in a fixed-size zeroizing buffer", "Zeroizing<[u8; KF23_KEY_AGENT_DEK_BYTES]>" in key_agent_server and "pub struct KeyAgentOpenResult(Zeroizing" in key_agent_server),
        ("server audit commit precedes DEK return", key_agent_server.index("KeyAgentAuditOutcome::DecryptionSucceeded") < key_agent_server.index("Ok(KeyAgentOpenResult(dek))")),
        ("audit adapter failures withhold the DEK", ".map_err(|_| KeyAgentServiceError::AuditUnavailable)?" in key_agent_server and "KeyAgentServiceError::AuditUnavailable" in key_agent_server),
        ("release-capability helper signs only after durable issuer registration", "registrar.register_issued_grant(&claims).await?" in key_agent_server and "let registered_claims" in key_agent_server and "sign_artifact_release_capability_v1(\n        registered_claims" in key_agent_server),
    ])

    trust_root = read(root, "platform/eghil-integrity/src/signature.rs")
    pg_lifecycle = read(root, "database/migrations/20261127000003_kf23_key_lifecycle.sql")
    pg_lifecycle_down = read(root, "database/migrations/20261127000003_kf23_key_lifecycle.down.sql")
    my_lifecycle = read(root, "database/migrations-mysql/20261127000003_kf23_key_lifecycle.sql")
    my_lifecycle_down = read(root, "database/migrations-mysql/20261127000003_kf23_key_lifecycle.down.sql")
    pg_lifecycle_pair = read(root, "database/migrations-pairs/20261127000003_kf23_key_lifecycle.up.sql")
    pg_lifecycle_down_pair = read(root, "database/migrations-pairs/20261127000003_kf23_key_lifecycle.down.sql")
    my_lifecycle_pair = read(root, "database/migrations-pairs/20261127000003_kf23_key_lifecycle.mysql.up.sql")
    my_lifecycle_down_pair = read(root, "database/migrations-pairs/20261127000003_kf23_key_lifecycle.mysql.down.sql")
    mysql_provision = read(root, "database/provisioning/mysql_kf23_key_agent.sql")
    pg_agent = read(root, "crates/adapters/src/database/postgres/hpke_key_agent.rs")
    my_agent = read(root, "crates/adapters/src/database/mysql/hpke_key_agent.rs")
    checks.extend([
        ("trust root has explicit epoch default and forward-only successor checks", "impl Default for TrustRoot" in trust_root and "epoch: 1" in trust_root and "next.epoch <= self.epoch" in trust_root and "next_key.public_key != old_key.public_key" in trust_root),
        ("key-agent trust-root reload is atomic and only accepts a safe successor", "pub fn reload_trust_root" in key_agent_server and "self.trust_root.write()" in key_agent_server and "current.permits_successor(&candidate" in key_agent_server and "pub fn trust_root_epoch" in key_agent_server),
        ("PostgreSQL and MySQL implement lifecycle administration in existing adapters", "impl ArtifactHpkeKeyLifecycleAdmin for PgHpkeKeyAgentStore" in pg_agent and "impl ArtifactHpkeKeyLifecycleAdmin for MySqlHpkeKeyAgentStore" in my_agent),
        ("lifecycle command supports enrollment, rotation and revocation for both credential types", all(token in read(root, "platform/eghil-contracts/src/key_agent.rs") for token in ("HpkeKeyLifecycleMutation::EnrollPeerCertificate", "HpkeKeyLifecycleMutation::RotatePeerCertificate", "HpkeKeyLifecycleMutation::RevokePeerCertificate", "HpkeKeyLifecycleMutation::EnrollRecipientKey", "HpkeKeyLifecycleMutation::RotateRecipientKey", "HpkeKeyLifecycleMutation::RevokeRecipientKey"))),
        ("lifecycle commands are canonical, idempotent and correlation-bound", "lifecycle_command_digest" in pg_agent and "lifecycle_command_digest" in my_agent and "stored_digest != command_digest" in pg_agent and "stored_digest != command_digest" in my_agent),
        ("lifecycle transactions lock host identity before first receipt snapshot", pg_agent.index("Self::lock_lifecycle_identity(&mut tx, command).await?") < pg_agent.index("Self::find_lifecycle_receipt_tx(&mut tx, command, &command_digest).await?", pg_agent.index("impl ArtifactHpkeKeyLifecycleAdmin")) and my_agent.index("Self::lock_lifecycle_identity(&mut tx, command).await?") < my_agent.index("Self::find_lifecycle_receipt_tx(&mut tx, command, &command_digest).await?", my_agent.index("impl ArtifactHpkeKeyLifecycleAdmin"))),
        ("credential epochs are monotonic and guarded by dedicated counter rows", "eghil_runtime_hpke_credential_epoch_counters" in pg_lifecycle and "eghil_runtime_hpke_credential_epoch_counters" in my_lifecycle and "FOR UPDATE" in pg_lifecycle and "FOR UPDATE" in my_lifecycle),
        ("MySQL triggers do not select from a table they modify", "FROM eghil_runtime_hpke_peer_certificates" not in my_lifecycle.split("CREATE TRIGGER trg_kf23_peer_certificate_epoch_guard",1)[1].split("END$$",1)[0] and "FROM eghil_runtime_hpke_recipient_keys" not in my_lifecycle.split("CREATE TRIGGER trg_kf23_recipient_key_epoch_guard",1)[1].split("END$$",1)[0]),
        ("lifecycle journal permits rotation and revocation events for the same credential epoch", "UNIQUE(authority_key,node_id,credential_kind,epoch,action)" in pg_lifecycle and "UNIQUE KEY uq_kf23_key_lifecycle_epoch_action(authority_key,node_id,credential_kind,epoch,action)" in my_lifecycle),
        ("credential update triggers enforce immutable material and one-way retirement", "active->retired/revoked" in pg_lifecycle and "active->retired/revoked" in my_lifecycle),
        ("MySQL trust-verifier broad credential UPDATE grants are revoked before column grants", mysql_provision.index("REVOKE SELECT, INSERT, UPDATE ON `YOUR_DB`.eghil_runtime_hpke_peer_certificates") < mysql_provision.index("GRANT UPDATE (status, revoked_at) ON `YOUR_DB`.eghil_runtime_hpke_peer_certificates") and mysql_provision.index("REVOKE SELECT, INSERT, UPDATE ON `YOUR_DB`.eghil_runtime_hpke_recipient_keys") < mysql_provision.index("GRANT UPDATE (status, revoked_at) ON `YOUR_DB`.eghil_runtime_hpke_recipient_keys") and "GRANT SELECT, INSERT, UPDATE ON `YOUR_DB`.eghil_runtime_hpke_peer_certificates" not in read(root, "database/provisioning/mysql_kf20_trust_verifier.sql") and "GRANT SELECT, INSERT, UPDATE ON `YOUR_DB`.eghil_runtime_hpke_recipient_keys" not in read(root, "database/provisioning/mysql_kf20_trust_verifier.sql") and read(root, "database/provisioning/mysql_kf20_trust_verifier.sql").count("REVOKE SELECT, INSERT, UPDATE ON `YOUR_DB`.eghil_runtime_hpke_") == 2),
        ("PostgreSQL trust-verifier credential UPDATE is narrowed by additive reversible migration", "REVOKE UPDATE ON eghil_runtime_hpke_peer_certificates,eghil_runtime_hpke_recipient_keys" in read(root, "database/migrations/20261127000004_kf23_credential_privilege_narrowing.up.sql") and "GRANT UPDATE (status,revoked_at)" in read(root, "database/migrations/20261127000004_kf23_credential_privilege_narrowing.up.sql") and "REVOKE UPDATE (status,revoked_at)" in read(root, "database/migrations/20261127000004_kf23_credential_privilege_narrowing.down.sql") and "GRANT UPDATE ON eghil_runtime_hpke_peer_certificates,eghil_runtime_hpke_recipient_keys" in read(root, "database/migrations/20261127000004_kf23_credential_privilege_narrowing.down.sql")),
        ("KF23 privilege-narrowing migration has all four synchronized variants", all((root / "database/migrations-pairs" / name).is_file() for name in ("20261127000004_kf23_credential_privilege_narrowing.up.sql", "20261127000004_kf23_credential_privilege_narrowing.down.sql", "20261127000004_kf23_credential_privilege_narrowing.mysql.up.sql", "20261127000004_kf23_credential_privilege_narrowing.mysql.down.sql")) and (root / "database/migrations-pairs/20261127000004_kf23_credential_privilege_narrowing.up.sql").read_bytes() == (root / "database/migrations/20261127000004_kf23_credential_privilege_narrowing.up.sql").read_bytes() and (root / "database/migrations-pairs/20261127000004_kf23_credential_privilege_narrowing.mysql.up.sql").read_bytes() == (root / "database/migrations-mysql/20261127000004_kf23_credential_privilege_narrowing.sql").read_bytes()),
        ("both database dialects revalidate live binding before success audit commit", "Self::validate_current_binding(&mut tx, claims).await" in pg_agent and "Self::insert_audit_event_tx(&mut tx, &event).await?" in pg_agent and "Self::validate_current_binding(&mut tx, claims).await" in my_agent and "Self::insert_audit_event_tx(&mut tx, &event).await?" in my_agent),
        ("key-agent withholds DEK if terminal live-binding audit fails", "record_success_if_current(" in key_agent_server and "KeyAgentAuditOutcome::DecryptionRejected" in key_agent_server and key_agent_server.index("record_success_if_current(") < key_agent_server.index("Ok(KeyAgentOpenResult(dek))")),
        ("KF23 lifecycle SQL migration copies and rollback variants are synchronized", pg_lifecycle_pair.encode() == pg_lifecycle.encode() and pg_lifecycle_down_pair.encode() == pg_lifecycle_down.encode() and my_lifecycle_pair.encode() == my_lifecycle.encode() and my_lifecycle_down_pair.encode() == my_lifecycle_down.encode()),
        ("KF23 lifecycle migration is registered in existing manifest", "20261127000003_kf23_key_lifecycle" in read(root, "database/migrations-pairs/manifest.toml")),
    ])

    checks.extend([
        ("remote opener receives complete authorization context", "pub struct ArtifactHpkeOpenContext" in secure and "grant: &'a ArtifactKeyReleaseGrant" in secure),
        ("HPKE envelope Debug redacts encapsulation and ciphertext", '"encapsulated_key", &"[REDACTED]"' in secure and '"ciphertext", &"[REDACTED]"' in secure),
        ("signed release capability is zeroized and debug-redacted", "impl Drop for SignedArtifactReleaseCapability" in secure and "[REDACTED]" in secure),
        ("GrantAccepted follows successful HPKE opener", secure.index("hpke_opener.open(open_context).await") < secure.index("GrantAccepted)).await?", secure.index("pub fn decrypt_verified_artifact_hpke"))),
    ])

    # Durable KF23 grant/replay/audit stores remain adapters in the existing
    # crate; the static checks do not claim database execution or qualification.
    pg_agent = read(root, "crates/adapters/src/database/postgres/hpke_key_agent.rs")
    my_agent = read(root, "crates/adapters/src/database/mysql/hpke_key_agent.rs")
    pg_migration = read(root, "database/migrations/20261127000001_kf23_key_agent_durable_grants.sql")
    pg_down = read(root, "database/migrations/20261127000001_kf23_key_agent_durable_grants.down.sql")
    my_migration = read(root, "database/migrations-mysql/20261127000001_kf23_key_agent_durable_grants.sql")
    my_agent_provision = read(root, "database/provisioning/mysql_kf23_key_agent.sql")
    trust_verifier_provision = read(root, "database/provisioning/mysql_kf20_trust_verifier.sql")
    checks.extend([
        ("PostgreSQL and MySQL key-agent stores are gated behind existing adapter features", "kf23-key-agent-postgres" in read(root, "crates/adapters/Cargo.toml") and "kf23-key-agent-mysql" in read(root, "crates/adapters/Cargo.toml")),
        ("both SQL stores implement grant registrar, replay ledger and audit ports", all(token in pg_agent and token in my_agent for token in ("ArtifactKeyAgentGrantRegistrar", "ArtifactKeyAgentReplayLedger", "ArtifactKeyAgentAudit"))),
        ("issuer and agent DB credentials are independently role-pinned", '"eghil_trust_verifier"' in pg_agent and '"eghil_key_agent"' in pg_agent and '"eghil_trust_verifier"' in my_agent and '"eghil_key_agent"' in my_agent),
        ("grant registration persists canonical claim snapshots before returning", "claims_canonical_json" in pg_agent and "claims_canonical_json" in my_agent and "same_issuance_intent" in pg_agent and "same_issuance_intent" in my_agent),
        ("issuer reconciliation recovers by stable challenge id without escalating privileges", 'WHERE challenge_id=$1"' in pg_agent and 'WHERE challenge_id=UUID_TO_BIN(?)"' in my_agent and "SELECT/INSERT-only for grants" in pg_agent and "SELECT/INSERT-only for grants" in my_agent),
        ("grant replay consumption is transactional and compare-and-set", "consumed_at IS NULL AND expires_at>clock_timestamp()" in pg_agent and "consumed_at IS NULL AND expires_at>UTC_TIMESTAMP(6)" in my_agent and "FOR UPDATE" in pg_agent and "FOR UPDATE" in my_agent),
        ("PostgreSQL consumption and authorization audit share one transaction", pg_agent.index("Self::insert_audit_event_tx(&mut tx, &authorization_consumed_event(claims))") < pg_agent.index("tx.commit().await.map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)", pg_agent.index("impl ArtifactKeyAgentReplayLedger"))),
        ("MySQL consumption and authorization audit share one transaction", my_agent.index("Self::insert_audit_event_tx(&mut tx, &authorization_consumed_event(claims))") < my_agent.index("tx.commit().await.map_err(|_| KeyAgentServiceError::ReplayOrFenceRejected)", my_agent.index("impl ArtifactKeyAgentReplayLedger"))),
        ("authorization audit is not written in a second service transaction", "consume_once(&peer_scope, &claims)" in key_agent_server and "AND append the `AuthorizationConsumed` audit" in read(root, "platform/eghil-contracts/src/key_agent.rs") and ".record(" not in key_agent_server.split("self.replay_ledger", 1)[1].split(".recipient_keys", 1)[0]),
        ("terminal audit API rejects split-transaction authorization events", "event.outcome == KeyAgentAuditOutcome::AuthorizationConsumed" in pg_agent and "event.outcome == KeyAgentAuditOutcome::AuthorizationConsumed" in my_agent),
        ("audit writes are tied to consumed grants and contain no DEK fields", "g.consumed_at IS NOT NULL" in pg_agent and "g.consumed_at IS NOT NULL" in my_agent and "INSERT INTO eghil_runtime_hpke_key_agent_audit" in pg_agent and "INSERT INTO eghil_runtime_hpke_key_agent_audit" in my_agent),
        ("KF19 roster digest reuses canonical shared inventory implementation", all(token in pg_agent and token in my_agent for token in ("fleet_inventory_sha256", "RuntimeFleetMemberRecord", "validate_fleet_integrity"))),
        ("KF19 fleet event history and each latest member event are checked", "COUNT(DISTINCT fleet_epoch)" in pg_agent and "COUNT(DISTINCT fleet_epoch)" in my_agent and "node_membership_epoch" in pg_agent and "node_membership_epoch" in my_agent),
        ("KF17 activation event binds event sequence and target manifest", "ae.event_sequence=h.event_sequence" in pg_agent and "ae.target_sha256=h.active_sha256" in pg_agent and "ae.event_sequence=h.event_sequence" in my_agent and "ae.target_sha256=h.active_sha256" in my_agent),
        ("KF18 serving node and lease bind exact authority sequence and manifest", "l.authority_event_sequence=n.authority_event_sequence" in pg_agent and "l.manifest_sha256=n.manifest_sha256" in pg_agent and "l.authority_event_sequence=n.authority_event_sequence" in my_agent and "l.manifest_sha256=n.manifest_sha256" in my_agent),
        ("PostgreSQL policies expose immutable fleet-head events to verifier and agent", "kf23_key_agent_fleet_head_events_read" in pg_migration and "kf23_trust_verifier_fleet_head_events_read" in pg_migration and "eghil_runtime_fleet_head_events" in pg_migration),
        ("PostgreSQL down migration removes only KF23 read/lock grants and policies", "DROP POLICY IF EXISTS kf23_key_agent_lock_only ON eghil_runtime_fleet_members" in pg_down and "DROP POLICY IF EXISTS kf23_trust_verifier_lock_only ON eghil_runtime_activation_heads" in pg_down and "REVOKE UPDATE (membership_epoch)" in pg_down and "eghil_runtime_fleet_head_events" in pg_down and "REVOKE SELECT ON eghil_runtime_activation_heads" in pg_down),
        ("MySQL key-agent principal is read-only except identity lock, one-shot consume and audit", "GRANT SELECT ON `YOUR_DB`.eghil_runtime_fleet_head_events" in my_agent_provision and "GRANT UPDATE (updated_at)" in my_agent_provision and "GRANT UPDATE (consumed_at)" in my_agent_provision and "GRANT INSERT ON `YOUR_DB`.eghil_runtime_hpke_key_agent_audit" in my_agent_provision and "GRANT UPDATE ON `YOUR_DB`.eghil_runtime_fleet_expected_host_identities" not in my_agent_provision),
        ("MySQL grant issuance role can inspect immutable fleet-head events", "eghil_runtime_fleet_head_events" in trust_verifier_provision),
        ("MySQL grant and audit placeholder counts match bound arguments", mysql_sql_bind_counts(my_agent)),
        ("MySQL epoch-to-DATETIME conversion is independent of session timezone", "TIMESTAMPADD(SECOND, ?, '1970-01-01 00:00:00')" in my_agent and "FROM_UNIXTIME" not in my_agent),
        ("SQL migration pair manifest records reversible KF23 migrations", all(name in read(root, "database/migrations-pairs/manifest.toml") for name in ("20261127000001_kf23_key_agent_durable_grants", "20261127000002_kf23_issuer_claim_recovery"))),
        ("PostgreSQL grant challenge is a typed FK to KF20 challenge", "challenge_id UUID NOT NULL UNIQUE" in pg_migration and "REFERENCES eghil_runtime_fleet_attestation_challenges(authority_key,node_id,challenge_id)" in pg_migration),
        ("PostgreSQL audit preserves UUID challenge type", "challenge_id UUID NOT NULL" in pg_migration and "challenge_id VARCHAR(256) NOT NULL" not in pg_migration and ".bind(challenge_id)" in pg_agent),
        ("Audit rows are FK-bound to the exact jti/grant/challenge tuple", "FOREIGN KEY(jti,grant_id,challenge_id)" in pg_migration and "UNIQUE (jti,grant_id,challenge_id)" in pg_migration and "FOREIGN KEY(jti,grant_id,challenge_id)" in my_migration and "UNIQUE KEY uq_kf23_jti_grant_challenge(jti,grant_id,challenge_id)" in my_migration),
        ("MySQL audit challenge is stored as binary UUID", "challenge_id BINARY(16) NOT NULL" in my_migration and "UUID_TO_BIN(?),?,g.authority_key" in my_agent),
        ("PostgreSQL exact KF20 challenge is checked against attestation", "AND a.challenge_id=$11" in pg_agent and "Uuid::parse_str(&claims.challenge_id)" in pg_agent),
        ("PostgreSQL key-agent verifies consumed challenge without nonce access", "ch.consumed_at IS NOT NULL" in pg_agent and "kf23_key_agent_consumed_challenge_read" in pg_migration and "GRANT SELECT (authority_key,node_id,challenge_id,consumed_at)" in pg_migration),
        ("MySQL grant challenge is binary FK to KF20 challenge", "challenge_id BINARY(16) NOT NULL" in my_migration and "REFERENCES eghil_runtime_fleet_attestation_challenges(authority_key,node_id,challenge_id)" in my_migration),
        ("MySQL exact KF20 challenge is checked against attestation", "AND BIN_TO_UUID(a.challenge_id)=?" in my_agent and ".bind(&claims.challenge_id)" in my_agent),
        ("MySQL key-agent sees only consumed challenge metadata, never nonce", "ch.consumed_at IS NOT NULL" in my_agent and "GRANT SELECT (authority_key,node_id,challenge_id,consumed_at)" in my_agent_provision and "GRANT SELECT ON `YOUR_DB`.eghil_runtime_fleet_attestation_challenges" not in my_agent_provision),
        ("Both dialects fence expected-host identity before snapshot locks", pg_agent.index("Self::lock_current_identity(tx, claims).await?") < pg_agent.index("sqlx::query(CURRENT_BINDING_SQL)") and my_agent.index("Self::lock_current_identity(tx, claims).await?") < my_agent.index("sqlx::query(CURRENT_BINDING_SQL)")),
        ("PostgreSQL parent identity fence locks only the expected identity row", "FOR UPDATE OF i" in pg_agent),
        ("MySQL parent identity fence locks only the expected identity alias", "FOR UPDATE OF i" in my_agent),
        ("MySQL 8.0.22+ profile uses SELECT-only shared state locks", "FOR SHARE" in my_agent and "MySQL 8.0.22+" in my_agent_provision),
        ("KF23 migration pair contains all dialect and rollback variants", all((root / "database/migrations-pairs" / name).is_file() for name in ("20261127000001_kf23_key_agent_durable_grants.up.sql", "20261127000001_kf23_key_agent_durable_grants.down.sql", "20261127000001_kf23_key_agent_durable_grants.mysql.up.sql", "20261127000001_kf23_key_agent_durable_grants.mysql.down.sql"))),
        ("Migration-pair copies exactly match authoritative migration files", (root / "database/migrations-pairs/20261127000001_kf23_key_agent_durable_grants.up.sql").read_bytes() == (root / "database/migrations/20261127000001_kf23_key_agent_durable_grants.sql").read_bytes() and (root / "database/migrations-pairs/20261127000001_kf23_key_agent_durable_grants.down.sql").read_bytes() == (root / "database/migrations/20261127000001_kf23_key_agent_durable_grants.down.sql").read_bytes() and (root / "database/migrations-pairs/20261127000001_kf23_key_agent_durable_grants.mysql.up.sql").read_bytes() == (root / "database/migrations-mysql/20261127000001_kf23_key_agent_durable_grants.sql").read_bytes() and (root / "database/migrations-pairs/20261127000001_kf23_key_agent_durable_grants.mysql.down.sql").read_bytes() == (root / "database/migrations-mysql/20261127000001_kf23_key_agent_durable_grants.down.sql").read_bytes()),
        ("issuer claim-recovery migration adds bounded claim snapshots in both dialects", "ADD COLUMN claims_canonical_json BYTEA" in read(root, "database/migrations/20261127000002_kf23_issuer_claim_recovery.up.sql") and "ADD COLUMN claims_canonical_json LONGBLOB" in read(root, "database/migrations-mysql/20261127000002_kf23_issuer_claim_recovery.sql") and "16384" in read(root, "database/migrations/20261127000002_kf23_issuer_claim_recovery.up.sql") and "16384" in read(root, "database/migrations-mysql/20261127000002_kf23_issuer_claim_recovery.sql")),
        ("issuer claim-recovery migration pair copies match source migrations", (root / "database/migrations-pairs/20261127000002_kf23_issuer_claim_recovery.up.sql").read_bytes() == (root / "database/migrations/20261127000002_kf23_issuer_claim_recovery.up.sql").read_bytes() and (root / "database/migrations-pairs/20261127000002_kf23_issuer_claim_recovery.mysql.up.sql").read_bytes() == (root / "database/migrations-mysql/20261127000002_kf23_issuer_claim_recovery.sql").read_bytes()),
        ("PostgreSQL fleet-head event policies are unique", pg_migration.count("CREATE POLICY kf23_key_agent_fleet_head_events_read") == 1 and pg_migration.count("CREATE POLICY kf23_trust_verifier_fleet_head_events_read") == 1),
        ("PostgreSQL rollback revokes consumed-challenge column access", "DROP POLICY IF EXISTS kf23_key_agent_consumed_challenge_read" in pg_down and "REVOKE SELECT (authority_key,node_id,challenge_id,consumed_at)" in pg_down),
        ("MySQL rollback revokes consumed-challenge column access", "REVOKE SELECT (authority_key,node_id,challenge_id,consumed_at)" in read(root, "database/migrations-mysql/20261127000001_kf23_key_agent_durable_grants.down.sql")),
    ])

    storage = read(root, "platform/eghil-storage/src/artifact.rs")
    checks.append(("encrypted artifact storage contract exists", "trait EncryptedArtifactStorage" in storage))
    secrets = read(root, "platform/eghil-configuration/src/secret_manager.rs")
    db_tests = read(root, "crates/adapters/tests/kf20_fleet_trust_tests.rs")
    kf20_pg = db_tests.split("mod postgres_tests", 1)[1].split("#[cfg(feature = \"mysql\")]", 1)[0]
    kf20_mysql = db_tests.split("mod mysql_tests", 1)[1]
    checks.extend([
        ("PostgreSQL KF23 live test uses real attestation-backed issuance and retry recovery", "pg_insert_kf23_enrollment" in kf20_pg and "register_issued_grant" in kf20_pg and "uncertain-commit retry must re-use the exact persisted claims" in kf20_pg),
        ("MySQL KF23 live test uses real attestation-backed issuance and retry recovery", "mysql_insert_kf23_enrollment" in kf20_mysql and "register_issued_grant" in kf20_mysql and "uncertain-commit retry must re-use the exact persisted claims" in kf20_mysql),
        ("PostgreSQL issuer instances race one challenge and converge on one reservation", "let competing_issuer = PgHpkeKeyAgentStore::new" in kf20_pg and "issuer.register_issued_grant(&claims)" in kf20_pg and "competing_issuer.register_issued_grant(&competing_claims)" in kf20_pg and "concurrent issuers must converge on exactly one canonical reservation" in kf20_pg),
        ("MySQL issuer instances race one challenge and converge on one reservation", "let competing_issuer = MySqlHpkeKeyAgentStore::new" in kf20_mysql and "issuer.register_issued_grant(&claims)" in kf20_mysql and "competing_issuer.register_issued_grant(&competing_claims)" in kf20_mysql and "concurrent issuers must converge on exactly one canonical reservation" in kf20_mysql),
        ("PostgreSQL KF23 database test proves audit-failure rollback", "invalid audit outcome must be rejected by the real migration constraint" in kf20_pg and "consumed_after_rollback" in kf20_pg),
        ("MySQL KF23 database test proves audit-failure rollback", "invalid audit outcome must be rejected by the real MySQL migration constraint" in kf20_mysql and "consumed_after_rollback" in kf20_mysql),
        ("both SQL dialect tests race concurrent grant consumption", "tokio::join!(" in kf20_pg and "pg_try_consume" in kf20_pg and "tokio::join!(" in kf20_mysql and "mysql_try_consume" in kf20_mysql),
        ("both SQL dialect tests enforce exactly one authorization audit and terminal result", "authorization_audits == 1" in kf20_pg and "second_terminal.is_err()" in kf20_pg and "authorization_audits == 1" in kf20_mysql and "second_terminal.is_err()" in kf20_mysql),
        ("key-agent live tests verify privilege separation and nonce minimization", "!can_issue && !nonce_column" in kf20_pg and "grant_insert == 0 && challenge_nonce == 0" in kf20_mysql),
        ("DB audit assertions use a separate observer, not key-agent SELECT", "observer: &PgPool" in kf20_pg and "observer: &MySqlPool" in kf20_mysql and "fetch_one(observer).await.unwrap()" in kf20_pg and "fetch_one(observer).await.unwrap()" in kf20_mysql),
        ("production key-agent keeps append-only audit write-only", "GRANT SELECT ON `YOUR_DB`.eghil_runtime_hpke_key_agent_audit" not in read(root, "database/provisioning/mysql_kf23_key_agent.sql") and "GRANT SELECT ON eghil_runtime_hpke_key_agent_audit TO eghil_key_agent" not in pg_migration),
        ("CI provisions the PostgreSQL key-agent role and invokes KF23 DB feature", all(all(x in read(root, workflow) for x in ("key_agent_password=key_agent_test_pw", "KF23_KEY_AGENT_POSTGRES_URL", "kf23-key-agent-postgres")) for workflow in (".github/workflows/kf20-production-qualification.yml", ".github/workflows/kf21-native-evidence-qualification.yml"))),
        ("CI invokes the MySQL key-agent provisioner and KF23 DB feature", all(all(x in read(root, workflow) for x in ("KF23_KEY_AGENT_MYSQL_URL", "KF23_KEY_AGENT_MYSQL_PASSWORD", "kf23-key-agent-mysql")) for workflow in (".github/workflows/kf20-production-qualification.yml", ".github/workflows/kf21-native-evidence-qualification.yml"))),
        ("KF23 qualification CI runs all source regressions with a pinned pytest runner", "pytest==9.2.0" in read(root, ".github/workflows/kf20-production-qualification.yml") and "python -m pytest -q scripts/tests/test_kf23*.py" in read(root, ".github/workflows/kf20-production-qualification.yml")),
        ("KF23 qualification CI checks formatting without mutating the checkout", "cargo fmt --all -- --check" in read(root, ".github/workflows/kf20-production-qualification.yml") and "cargo fmt --all\n" not in read(root, ".github/workflows/kf20-production-qualification.yml")),
        ("KF23 qualification CI compiles, tests and lints encrypted-artifact server core", all(value in read(root, ".github/workflows/kf20-production-qualification.yml") for value in ("cargo check --locked -p eghil-runtime-control --features encrypted-artifacts --all-targets", "cargo test --locked -p eghil-runtime-control --features encrypted-artifacts", "cargo clippy --locked -p eghil-runtime-control --features encrypted-artifacts --all-targets -- -D warnings"))),
        ("KF23 qualification workflow triggers on KF23 guard/test changes", "- 'scripts/kf23*'" in read(root, ".github/workflows/kf20-production-qualification.yml") and "- 'scripts/tests/test_kf23*'" in read(root, ".github/workflows/kf20-production-qualification.yml")),
        ("local KF23 qualification script includes encrypted-artifact compile/test/clippy", all(value in read(root, "scripts/kf23_qualification.sh") for value in ("cargo check --locked -p eghil-runtime-control --features encrypted-artifacts --all-targets", "cargo test --locked -p eghil-runtime-control --features encrypted-artifacts", "cargo clippy --locked -p eghil-runtime-control --features encrypted-artifacts --all-targets -- -D warnings"))),
        ("KF23 mandatory-mTLS listener is feature-gated in the existing runtime-control package", 'key-agent-server = ["encrypted-artifacts"' in read(root, "platform/eghil-runtime-control/Cargo.toml") and 'pub mod hpke_key_agent_listener;' in read(root, "platform/eghil-runtime-control/src/lib.rs")),
        ("KF23 listener enforces mandatory TLS 1.3 client-certificate verification", "WebPkiClientVerifier::builder(Arc::new(roots))" in read(root, "platform/eghil-runtime-control/src/hpke_key_agent_listener.rs") and "builder_with_protocol_versions(&[&rustls::version::TLS13])" in read(root, "platform/eghil-runtime-control/src/hpke_key_agent_listener.rs")),
        ("KF23 listener derives peer identity from TLS leaf certificate and active credential resolver", "peer_certificates()" in read(root, "platform/eghil-runtime-control/src/hpke_key_agent_listener.rs") and "resolve_active_host(&certificate_digest)" in read(root, "platform/eghil-runtime-control/src/hpke_key_agent_listener.rs") and "AuthenticatedKeyAgentPeer::from_verified_mtls" in read(root, "platform/eghil-runtime-control/src/hpke_key_agent_listener.rs")),
        ("KF23 listener bounds requests, headers, handshake, body time and concurrent connections", all(token in read(root, "platform/eghil-runtime-control/src/hpke_key_agent_listener.rs") for token in ("MAX_REQUEST_BYTES: usize = 32 * 1024", "MAX_HEADER_BYTES: usize = 8 * 1024", "TLS_HANDSHAKE_TIMEOUT", "REQUEST_BODY_TIMEOUT", "Semaphore::new(config.max_concurrent_connections)", "Limited::new(request.into_body(), MAX_REQUEST_BYTES)"))),
        ("KF23 CI compiles, tests and lints mandatory-mTLS listener feature", all(value in read(root, ".github/workflows/kf20-production-qualification.yml") for value in ("cargo check --locked -p eghil-runtime-control --features key-agent-server --all-targets", "cargo test --locked -p eghil-runtime-control --features key-agent-server", "cargo clippy --locked -p eghil-runtime-control --features key-agent-server --all-targets -- -D warnings"))),
        ("local KF23 qualification script includes mandatory-mTLS listener gates", all(value in read(root, "scripts/kf23_qualification.sh") for value in ("cargo check --locked -p eghil-runtime-control --features key-agent-server --all-targets", "cargo test --locked -p eghil-runtime-control --features key-agent-server", "cargo clippy --locked -p eghil-runtime-control --features key-agent-server --all-targets -- -D warnings"))),
        ("mTLS peer identity carries authority/node scope into the protected HPKE key provider", "ResolvedKeyAgentPeerIdentity" in key_agent_server and "peer.authority_key()" in key_agent_server and "peer.node_id()" in key_agent_server and "SELECT c.authority_key, c.node_id, c.host_identity_sha256" in pg_agent and "SELECT c.authority_key, c.node_id, c.host_identity_sha256" in my_agent),
        ("PostgreSQL and MySQL key-agent adapters implement active mTLS peer resolution on their dedicated agent pools", "impl KeyAgentPeerIdentityResolver for PgHpkeKeyAgentStore" in pg_agent and ".fetch_optional(&self.agent_pool)" in pg_agent and "impl KeyAgentPeerIdentityResolver for MySqlHpkeKeyAgentStore" in my_agent and ".fetch_optional(&self.agent_pool)" in my_agent),
        ("mTLS peer resolution rejects revoked, retired, expired, future and stale-host certificates", all(token in pg_agent and token in my_agent for token in ("c.status='active'", "c.revoked_at IS NULL", "c.not_before<=", "c.not_after>", "i.host_identity_sha256=c.host_identity_sha256"))),
        ("mTLS peer resolver trait is available to persistence adapters without enabling the HTTP listener", "pub trait KeyAgentPeerIdentityResolver" in read(root, "platform/eghil-contracts/src/key_agent.rs") and "KeyAgentPeerIdentityResolver" in read(root, "platform/eghil-runtime-control/src/lib.rs") and "KeyAgentPeerIdentityResolver" in read(root, "platform/eghil-contracts/src/lib.rs")),
    ])

    checks.extend([
        ("secret manager scopes workload by tenant", "tenant_scope != secret_ref.tenant_scope" in secrets),
        ("secret manager bounds credential lease TTL", "24 * 60 * 60" in secrets),
        ("secret issue failures revoke unauthorized provider lease", "provider.revoke(&lease.handle).await.is_err()" in secrets),
        ("secret renew passes existing leased secret to provider", "provider.renew(lease, requested_ttl)" in secrets),
        ("secret renew failures attempt remote revocation", "provider.revoke(&renewed.handle).await.is_ok()" in secrets),
    ])

    failed = [name for name, passed in checks if not passed]
    for name, passed in checks:
        print(f"{'PASS' if passed else 'FAIL'}: {name}")
    print(f"INFO: Cargo manifests unchanged: {len(current_manifests)}")
    print(f"INFO: Locked package/version tuples unchanged: {len(current_locked_packages)}")
    print(f"INFO: TOML files parsed: {parsed_toml}")
    print("INFO: Rust compilation/tests are not performed by this guard.")
    if failed:
        fail("source invariant checks failed: " + "; ".join(failed))
    print("PASS: KF23 static source guard")
    return 0


if __name__ == "__main__":
    sys.exit(main())
