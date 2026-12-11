from __future__ import annotations

from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def test_trust_root_rotation_is_epoch_monotonic_and_non_rebinding() -> None:
    source = read("platform/eghil-integrity/src/signature.rs")
    assert "impl Default for TrustRoot" in source
    assert "epoch: 1" in source
    successor = source.split("pub fn permits_successor", 1)[1].split("pub fn is_revoked", 1)[0]
    assert "next.epoch <= self.epoch" in successor
    assert "self.revoked_keys.iter().any(|id| !next.is_revoked(id))" in successor
    assert "next_key.public_key != old_key.public_key" in successor
    assert "!next.is_authorized_for_role(role, id) && !next.is_revoked(id)" in successor


def test_key_agent_installs_only_forward_trust_root_successors() -> None:
    service = read("platform/eghil-runtime-control/src/hpke_key_agent_server.rs")
    reload = service.split("pub fn reload_trust_root", 1)[1].split("pub fn trust_root_epoch", 1)[0]
    assert "self.trust_root.write()" in reload
    assert "current.permits_successor(&candidate" in reload
    assert "*current = candidate" in reload
    assert "pub fn trust_root_epoch" in service


def test_lifecycle_command_validates_scope_reason_digest_epoch_and_validity_window() -> None:
    service = read("platform/eghil-contracts/src/key_agent.rs")
    validation = service.split("pub fn validate_hpke_key_lifecycle_command", 1)[1].split("/// Durable administrator port", 1)[0]
    for check in (
        "valid_identifier(&command.authority_key, 160)",
        "valid_identifier(&command.node_id, 128)",
        "valid_identifier(&command.actor_id, 256)",
        "valid_reason(&command.reason_code)",
        "command.correlation_id.is_nil()",
        "is_sha256(certificate_sha256)",
        "is_sha256(public_key_sha256)",
        "*expected_epoch > 0",
        "valid_window(*not_before_unix_seconds, *not_after_unix_seconds, now_unix_seconds)",
    ):
        assert check in validation


def test_both_adapters_serialize_lifecycle_mutations_and_recover_by_correlation_id() -> None:
    for driver, store_type in (("postgres", "PgHpkeKeyAgentStore"), ("mysql", "MySqlHpkeKeyAgentStore")):
        store = read(f"crates/adapters/src/database/{driver}/hpke_key_agent.rs")
        admin = store.split(f"impl ArtifactHpkeKeyLifecycleAdmin for {store_type}", 1)[1]
        lock = admin.index("Self::lock_lifecycle_identity(&mut tx, command).await?")
        receipt = admin.index("Self::find_lifecycle_receipt_tx(&mut tx, command, &command_digest).await?")
        assert lock < receipt
        assert "lifecycle_command_digest(command)" in admin
        assert "Self::append_lifecycle_event" in admin
        assert "tx.commit().await" in admin
        assert "async fn reconcile_lifecycle_receipt" in store
        assert "stored_digest != command_digest" in store


def test_lifecycle_migrations_are_paired_reversible_and_action_epoch_unique() -> None:
    pg = read("database/migrations/20261127000003_kf23_key_lifecycle.sql")
    pg_down = read("database/migrations/20261127000003_kf23_key_lifecycle.down.sql")
    mysql = read("database/migrations-mysql/20261127000003_kf23_key_lifecycle.sql")
    mysql_down = read("database/migrations-mysql/20261127000003_kf23_key_lifecycle.down.sql")
    manifest = read("database/migrations-pairs/manifest.toml")
    assert "UNIQUE(authority_key,node_id,credential_kind,epoch,action)" in pg
    assert "UNIQUE KEY uq_kf23_key_lifecycle_epoch_action(authority_key,node_id,credential_kind,epoch,action)" in mysql
    assert "DROP TABLE IF EXISTS eghil_runtime_hpke_key_lifecycle_events" in pg_down
    assert "DROP TABLE IF EXISTS eghil_runtime_hpke_key_lifecycle_events" in mysql_down
    assert "20261127000003_kf23_key_lifecycle" in manifest
    assert (ROOT / "database/migrations/20261127000003_kf23_key_lifecycle.sql").read_bytes() == (ROOT / "database/migrations-pairs/20261127000003_kf23_key_lifecycle.up.sql").read_bytes()
    assert (ROOT / "database/migrations-mysql/20261127000003_kf23_key_lifecycle.sql").read_bytes() == (ROOT / "database/migrations-pairs/20261127000003_kf23_key_lifecycle.mysql.up.sql").read_bytes()


def test_credential_epochs_use_transactional_counters_and_safe_mysql_triggers() -> None:
    pg = read("database/migrations/20261127000003_kf23_key_lifecycle.sql")
    mysql = read("database/migrations-mysql/20261127000003_kf23_key_lifecycle.sql")
    assert "eghil_runtime_hpke_credential_epoch_counters" in pg
    assert "eghil_runtime_hpke_credential_epoch_counters" in mysql
    assert "FOR UPDATE" in pg and "FOR UPDATE" in mysql
    peer_trigger = mysql.split("CREATE TRIGGER trg_kf23_peer_certificate_epoch_guard", 1)[1].split("END$$", 1)[0]
    key_trigger = mysql.split("CREATE TRIGGER trg_kf23_recipient_key_epoch_guard", 1)[1].split("END$$", 1)[0]
    assert "FROM eghil_runtime_hpke_peer_certificates" not in peer_trigger
    assert "FROM eghil_runtime_hpke_recipient_keys" not in key_trigger
    assert "FROM eghil_runtime_hpke_credential_epoch_counters" in peer_trigger
    assert "FROM eghil_runtime_hpke_credential_epoch_counters" in key_trigger


def test_mysql_provisioning_removes_wide_kf20_update_before_scoped_lifecycle_update() -> None:
    provision = read("database/provisioning/mysql_kf23_key_agent.sql")
    for table in ("eghil_runtime_hpke_peer_certificates", "eghil_runtime_hpke_recipient_keys"):
        revoke = f"REVOKE SELECT, INSERT, UPDATE ON `YOUR_DB`.{table} FROM 'eghil_trust_verifier'@'%'"
        narrow = f"GRANT UPDATE (status, revoked_at) ON `YOUR_DB`.{table} TO 'eghil_trust_verifier'@'%'"
        assert revoke in provision
        assert narrow in provision
        assert provision.index(revoke) < provision.index(narrow)


def test_lifecycle_rows_are_append_only_and_credential_material_is_immutable() -> None:
    for path in (
        "database/migrations/20261127000003_kf23_key_lifecycle.sql",
        "database/migrations-mysql/20261127000003_kf23_key_lifecycle.sql",
    ):
        source = read(path)
        assert "active->retired/revoked" in source
        assert "key lifecycle events are append-only" in source
        assert "credential_epoch_counters" in source


def test_success_audit_rechecks_live_binding_under_the_same_host_lock() -> None:
    service = read("platform/eghil-runtime-control/src/hpke_key_agent_server.rs")
    assert "record_success_if_current(" in service
    assert service.index("record_success_if_current(") < service.index("Ok(KeyAgentOpenResult(dek))")
    for driver in ("postgres", "mysql"):
        store = read(f"crates/adapters/src/database/{driver}/hpke_key_agent.rs")
        finalizer = store.split("fn record_success_if_current", 1)[1].split("\n}\n", 1)[0]
        assert "Self::validate_current_binding(&mut tx, claims).await" in finalizer
        assert "Self::insert_audit_event_tx(&mut tx, &event).await?" in finalizer
        assert "tx.commit().await" in finalizer


def test_live_pg_and_mysql_tests_cover_rotation_revocation_and_post_revocation_release_denial() -> None:
    source = read("crates/adapters/tests/kf20_fleet_trust_tests.rs")
    for block in (
        source.split("async fn exercise_kf23_pg_database_invariants", 1)[1].split("#[cfg(feature = \"mysql\")]", 1)[0],
        source.split("async fn exercise_kf23_mysql_database_invariants", 1)[1].split("#[cfg(feature = \"mysql\")]\nmod mysql_tests", 1)[0],
    ):
        assert "RotateRecipientKey" in block
        assert "RevokeRecipientKey" in block
        assert "RotatePeerCertificate" in block
        assert "RevokePeerCertificate" in block
        assert "record_success_if_current(&claims, post_revocation_success).await.is_err()" in block
        assert "lifecycle_events" in block and "COUNT(*) FROM eghil_runtime_hpke_key_lifecycle_events" in block
        assert "eghil_runtime_hpke_credential_epoch_counters" in block


def test_kf20_mysql_bootstrap_cannot_restore_wide_credential_update() -> None:
    bootstrap = read("database/provisioning/mysql_kf20_trust_verifier.sql")
    assert "GRANT SELECT, INSERT, UPDATE ON `YOUR_DB`.eghil_runtime_hpke_peer_certificates" not in bootstrap
    assert "GRANT SELECT, INSERT, UPDATE ON `YOUR_DB`.eghil_runtime_hpke_recipient_keys" not in bootstrap
    assert bootstrap.count("REVOKE SELECT, INSERT, UPDATE ON `YOUR_DB`.eghil_runtime_hpke_") == 2
    assert bootstrap.count("GRANT UPDATE (status, revoked_at)") == 2


def test_success_finalization_port_fails_closed_for_unqualified_adapters() -> None:
    service = read("platform/eghil-contracts/src/key_agent.rs")
    trait = service.split("pub trait ArtifactKeyAgentAudit", 1)[1].split("/// The returned key", 1)[0]
    assert "Fail closed by default" in trait
    assert "Err(KeyAgentServiceError::AuditUnavailable)" in trait
    assert "self.record(event).await" not in trait


def test_postgres_trust_verifier_has_column_scoped_credential_updates() -> None:
    original_up = read("database/migrations/20261127000001_kf23_key_agent_durable_grants.sql")
    original_down = read("database/migrations/20261127000001_kf23_key_agent_durable_grants.down.sql")
    up = read("database/migrations/20261127000004_kf23_credential_privilege_narrowing.up.sql")
    down = read("database/migrations/20261127000004_kf23_credential_privilege_narrowing.down.sql")
    assert "GRANT SELECT,INSERT,UPDATE ON eghil_runtime_hpke_peer_certificates,eghil_runtime_hpke_recipient_keys TO eghil_trust_verifier" in original_up
    assert "REVOKE SELECT,INSERT,UPDATE ON eghil_runtime_hpke_peer_certificates,eghil_runtime_hpke_recipient_keys FROM eghil_trust_verifier" in original_down
    assert "REVOKE UPDATE ON eghil_runtime_hpke_peer_certificates,eghil_runtime_hpke_recipient_keys" in up
    assert "GRANT UPDATE (status,revoked_at)" in up
    assert "REVOKE UPDATE (status,revoked_at)" in down
    assert "GRANT UPDATE ON eghil_runtime_hpke_peer_certificates,eghil_runtime_hpke_recipient_keys" in down
