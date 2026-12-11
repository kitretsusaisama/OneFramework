from __future__ import annotations

from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def test_claim_model_separates_stable_intent_from_per_attempt_fields() -> None:
    model = read("platform/eghil-contracts/src/key_agent.rs")
    intent = model.split("pub fn same_issuance_intent", 1)[1].split("}\n}", 1)[0]
    for field in (
        "challenge_id", "host_identity_sha256", "client_certificate_sha256",
        "evidence_receipt_id", "tenant_id", "artifact_id", "release_id",
        "recipient_key_id", "recipient_public_key_sha256", "envelope_sha256",
        "aad_sha256", "runtime_generation", "fencing_token", "policy_epoch",
        "single_use", "hpke_suite", "hpke_mode",
    ):
        assert f"self.{field} == other.{field}" in intent
    for volatile in ("jti", "grant_id", "issued_at_unix_seconds", "expires_at_unix_seconds"):
        assert f"self.{volatile} == other.{volatile}" not in intent


def test_both_dialects_persist_and_verify_the_exact_claim_snapshot() -> None:
    for driver in ("postgres", "mysql"):
        store = read(f"crates/adapters/src/database/{driver}/hpke_key_agent.rs")
        assert "claims_canonical_json" in store
        assert "serde_json::from_slice(&bytes)" in store
        assert "canonical != bytes" in store
        assert "hex_sha256(&bytes) != stored_digest" in store
        assert "!persisted.same_issuance_intent(claims)" in store
        assert "consumed_at.is_some() || !live" in store
        assert "reconcile_issued_grant(claims, challenge_id).await" in store


def test_registration_returns_persisted_claims_before_signing() -> None:
    service = read("platform/eghil-runtime-control/src/hpke_key_agent_server.rs")
    helper = service.split("pub async fn register_and_sign_artifact_release_capability_v1", 1)[1].split("/// Protected RFC 9180", 1)[0]
    assert "registrar.register_issued_grant(&claims).await?" in helper
    assert "sign_artifact_release_capability_v1(\n        registered_claims" in helper
    assert helper.index("registrar.register_issued_grant") < helper.rindex("sign_artifact_release_capability_v1")


def test_both_database_dialects_have_reversible_claim_snapshot_migrations() -> None:
    pg_up = read("database/migrations/20261127000002_kf23_issuer_claim_recovery.up.sql")
    pg_down = read("database/migrations/20261127000002_kf23_issuer_claim_recovery.down.sql")
    my_up = read("database/migrations-mysql/20261127000002_kf23_issuer_claim_recovery.sql")
    my_down = read("database/migrations-mysql/20261127000002_kf23_issuer_claim_recovery.down.sql")
    manifest = read("database/migrations-pairs/manifest.toml")
    assert "ADD COLUMN claims_canonical_json BYTEA" in pg_up
    assert "DROP COLUMN IF EXISTS claims_canonical_json" in pg_down
    assert "ADD COLUMN claims_canonical_json LONGBLOB" in my_up
    assert "DROP COLUMN claims_canonical_json" in my_down
    assert "20261127000002_kf23_issuer_claim_recovery" in manifest
    for src, pair in (
        ("database/migrations/20261127000002_kf23_issuer_claim_recovery.up.sql", "database/migrations-pairs/20261127000002_kf23_issuer_claim_recovery.up.sql"),
        ("database/migrations-mysql/20261127000002_kf23_issuer_claim_recovery.sql", "database/migrations-pairs/20261127000002_kf23_issuer_claim_recovery.mysql.up.sql"),
    ):
        assert (ROOT / src).read_bytes() == (ROOT / pair).read_bytes()


def test_live_pg_and_mysql_scenarios_retry_same_challenge_with_regenerated_ids() -> None:
    tests = read("crates/adapters/tests/kf20_fleet_trust_tests.rs")
    for block in (tests.split("mod postgres_tests", 1)[1].split("#[cfg(feature = \"mysql\")]", 1)[0], tests.split("mod mysql_tests", 1)[1]):
        assert "retry_claims.jti = format!" in block
        assert "retry_claims.grant_id = format!" in block
        assert "register_issued_grant(&retry_claims).await.unwrap()" in block
        assert "assert_eq!(recovered, claims" in block
        assert "assert_eq!(rows, 1" in block


def test_live_pg_and_mysql_scenarios_race_independent_issuers_on_one_challenge() -> None:
    tests = read("crates/adapters/tests/kf20_fleet_trust_tests.rs")
    pg = tests.split("async fn exercise_kf23_pg_database_invariants", 1)[1].split("#[cfg(feature = \"mysql\")]", 1)[0]
    mysql = tests.split("async fn exercise_kf23_mysql_database_invariants", 1)[1].split("#[cfg(feature = \"mysql\")]\nmod mysql_tests", 1)[0]
    for block in (pg, mysql):
        assert "let competing_issuer" in block
        assert "tokio::join!(" in block
        assert "issuer.register_issued_grant(&claims)" in block
        assert "competing_issuer.register_issued_grant(&competing_claims)" in block
        assert "concurrent issuers must converge on exactly one canonical reservation" in block
