from __future__ import annotations

from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def source(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def test_postgres_consumption_and_authorization_audit_are_one_transaction() -> None:
    text = source("crates/adapters/src/database/postgres/hpke_key_agent.rs")
    body = text.split("impl ArtifactKeyAgentReplayLedger", 1)[1].split(
        "impl ArtifactKeyAgentAudit", 1
    )[0]
    consume = body.index("UPDATE eghil_runtime_hpke_key_agent_grants SET consumed_at")
    audit = body.index("insert_audit_event_tx(&mut tx, &authorization_consumed_event(claims))")
    commit = body.index("tx.commit().await", audit)
    assert consume < audit < commit
    assert "INSERT INTO eghil_runtime_hpke_key_agent_audit" in text


def test_mysql_consumption_and_authorization_audit_are_one_transaction() -> None:
    text = source("crates/adapters/src/database/mysql/hpke_key_agent.rs")
    body = text.split("impl ArtifactKeyAgentReplayLedger", 1)[1].split(
        "impl ArtifactKeyAgentAudit", 1
    )[0]
    consume = body.index("UPDATE eghil_runtime_hpke_key_agent_grants SET consumed_at")
    audit = body.index("insert_audit_event_tx(&mut tx, &authorization_consumed_event(claims))")
    commit = body.index("tx.commit().await", audit)
    assert consume < audit < commit
    assert "INSERT INTO eghil_runtime_hpke_key_agent_audit" in text


def test_service_does_not_split_authorization_audit_from_replay_ledger_commit() -> None:
    text = source("platform/eghil-runtime-control/src/hpke_key_agent_server.rs")
    assert "consume_once(&peer_scope, &claims)" in text
    assert "KeyAgentAuditOutcome::AuthorizationConsumed,\n                &claims" not in text
    assert "AuthorizationConsumed` audit" in source("platform/eghil-contracts/src/key_agent.rs")


def test_terminal_audit_port_rejects_authorization_consumed_events() -> None:
    for driver in ("postgres", "mysql"):
        text = source(f"crates/adapters/src/database/{driver}/hpke_key_agent.rs")
        assert "if event.outcome == KeyAgentAuditOutcome::AuthorizationConsumed" in text


def test_mock_ledger_models_atomic_consumption_and_audit() -> None:
    text = source("platform/eghil-runtime-control/src/hpke_key_agent_server.rs")
    mock_ledger = text.split("impl ArtifactKeyAgentReplayLedger for MockLedger", 1)[1].split(
        "struct MockAudit", 1
    )[0]
    assert "used.insert(claims.jti.clone())" in mock_ledger
    assert "audit_events" in mock_ledger
    assert "KeyAgentAuditOutcome::AuthorizationConsumed" in mock_ledger


def test_terminal_audit_failure_still_withholds_dek_after_atomic_authorization_audit() -> None:
    text = source("platform/eghil-runtime-control/src/hpke_key_agent_server.rs")
    test_body = text.split("async fn success_audit_failure_withholds_the_dek", 1)[1].split(
        "#[test]", 1
    )[0]
    assert "FailOnFirstAuditRecord" in test_body
    assert "KeyAgentAuditOutcome::AuthorizationConsumed" in test_body
    assert "Err(KeyAgentServiceError::AuditUnavailable)" in test_body
    assert "assert_eq!(events.len(), 1)" in test_body


def test_database_harness_observes_audit_without_expanding_key_agent_privileges() -> None:
    test = source("crates/adapters/tests/kf20_fleet_trust_tests.rs")
    mysql_provision = source("database/provisioning/mysql_kf23_key_agent.sql")
    pg_migration = source("database/migrations/20261127000001_kf23_key_agent_durable_grants.sql")
    assert "GRANT INSERT ON `YOUR_DB`.eghil_runtime_hpke_key_agent_audit" in mysql_provision
    assert "GRANT SELECT ON `YOUR_DB`.eghil_runtime_hpke_key_agent_audit" not in mysql_provision
    assert "GRANT INSERT ON eghil_runtime_hpke_key_agent_audit TO eghil_key_agent" in pg_migration
    assert "GRANT SELECT ON eghil_runtime_hpke_key_agent_audit TO eghil_key_agent" not in pg_migration
    assert "fetch_one(observer).await.unwrap()" in test
    assert "observer: &PgPool" in test and "observer: &MySqlPool" in test


def test_ci_compiles_and_executes_kf23_live_database_scenarios_for_both_dialects() -> None:
    for workflow in (
        ".github/workflows/kf20-production-qualification.yml",
        ".github/workflows/kf21-native-evidence-qualification.yml",
    ):
        text = source(workflow)
        assert "kf23-key-agent-postgres" in text
        assert "kf23-key-agent-mysql" in text
        assert "KF23_KEY_AGENT_POSTGRES_URL" in text
        assert "KF23_KEY_AGENT_MYSQL_URL" in text
        assert "--test kf20_fleet_trust_tests -- --ignored" in text
