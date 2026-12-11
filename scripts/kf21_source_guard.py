#!/usr/bin/env python3
"""KF21 source-static invariants for native host evidence and provenance."""
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
checks = []

def check(name: str, condition: bool, evidence: str) -> None:
    checks.append((name, bool(condition), evidence))

contract = (ROOT / "platform/eghil-contracts/src/runtime_fleet_trust.rs").read_text()
broker = (ROOT / "platform/eghil-runtime-control/src/fleet_attestation_broker.rs").read_text()
manager = (ROOT / "platform/eghil-runtime-control/src/fleet_trust.rs").read_text()
lib = (ROOT / "platform/eghil-runtime-control/src/lib.rs").read_text()
cargo = (ROOT / "platform/eghil-runtime-control/Cargo.toml").read_text()
pg = (ROOT / "crates/adapters/src/database/postgres/runtime_fleet_trust.rs").read_text()
my = (ROOT / "crates/adapters/src/database/mysql/runtime_fleet_trust.rs").read_text()
pg_up = (ROOT / "database/migrations-pairs/20261126000005_kf21_provider_evidence_provenance.up.sql").read_text()
pg_down = (ROOT / "database/migrations-pairs/20261126000005_kf21_provider_evidence_provenance.down.sql").read_text()
my_up = (ROOT / "database/migrations-pairs/20261126000005_kf21_provider_evidence_provenance.mysql.up.sql").read_text()
my_down = (ROOT / "database/migrations-pairs/20261126000005_kf21_provider_evidence_provenance.mysql.down.sql").read_text()
pg_mirror = (ROOT / "database/migrations/20261126000005_kf21_provider_evidence_provenance.sql").read_text()
my_mirror = (ROOT / "database/migrations-mysql/20261126000005_kf21_provider_evidence_provenance.sql").read_text()
manifest = (ROOT / "database/migrations-pairs/manifest.toml").read_text()
db_tests = (ROOT / "crates/adapters/tests/kf20_fleet_trust_tests.rs").read_text()
mysql_guard = (ROOT / "crates/adapters/src/database/mysql/guarded.rs").read_text()
workflow = (ROOT / ".github/workflows/kf21-native-evidence-qualification.yml").read_text()

check("KF21 v2 provider identity schema is explicit", "https://eghil.dev/attestation/host-identity/v2" in contract and "KF21_PROVIDER_IDENTITY_SCHEMA" in broker, "v2 is distinct from the legacy KF20 provider statement")
check("native evidence has a strict maximum size", "KF21_MAX_NATIVE_EVIDENCE_BYTES: usize = 256 * 1024" in contract and "self.bytes.len() > KF21_MAX_NATIVE_EVIDENCE_BYTES" in contract, "native evidence input is memory bounded")
check("broker has fail-fast bounded verification/signing concurrency", "KF21_MAX_CONCURRENT_NATIVE_EVIDENCE: usize = 16" in contract and "try_acquire_owned()" in broker and "evidence_slots" in broker, "in-flight parser and signer work cannot create an unbounded evidence queue")
check("native evidence debug output redacts proof bytes", '"[REDACTED]"' in contract and '"byte_len"' in contract, "raw evidence is not written through Debug")
check("caller cannot label native provider or evidence format", "pub struct RuntimeNativeHostEvidence {\n    /// Opaque bytes only" in contract and "evidence.provider_id" not in broker and "evidence.evidence_format" not in broker, "provider and format are derived exclusively by the configured verifier")
check("provider verifier has no default permissive implementation", "pub trait RuntimeNativeHostEvidenceVerifier" in contract and "impl RuntimeNativeHostEvidenceVerifier for" not in contract, "native evidence validation must be supplied by an explicit provider adapter")
check("verified native result includes provider and format provenance", all(x in contract for x in ["pub provider_id: String", "pub evidence_format: String", "pub verifier_id: String", "pub verifier_version: String"]), "provider metadata comes from verifier output, not only caller labels")
check("remote signer is an explicit deadline-bound KMS/HSM port", "pub trait RuntimeFleetRemoteSigner" in contract and "deadline_unix_ms: i64" in contract and "signing key" in contract.lower(), "private key material remains outside the runtime control plane and signer work is bounded")
check("provider evidence receipt retains exact statement/signature/digests", all(x in contract for x in ["statement_sha256: String", "signed_statement: Vec<u8>", "signature_envelope_json: String", "evidence_sha256: String"]), "durable receipt supports post-event audit")
check("raw native evidence is excluded from durable schema", "native_evidence_bytes" not in pg_up + my_up and "evidence_sha256" in pg_up and "evidence_sha256" in my_up, "only the digest and signed broker statement are stored")
check("provider statement canonicalization uses typed schema", "let statement: RuntimeProviderIdentityStatement = serde_json::from_slice(&self.signed_statement)" in contract and "let canonical = serde_json::to_vec(&statement)" in contract, "canonical bytes preserve the strict typed field order")
check("provider provenance is bound to signed statement fields", all(x in contract for x in ["statement.provider_id.as_deref()", "statement.evidence_format.as_deref()", "statement.evidence_sha256.as_deref()", "statement.verifier_id.as_deref()", "statement.verifier_version.as_deref()"]), "mutable DB metadata must agree with signed provenance")
check("host receipt cross-checks provider identity and lifetime", all(x in contract for x in ["provider_statement.challenge_nonce != self.challenge_nonce", "provider_statement.serving_key_id != self.key_id", "provider_statement.expires_at_unix_ms < self.expires_at_unix_ms"]), "provider proof remains valid across the serving attestation lifetime")
check("broker requires an enforcing independent identity root", all(x in broker for x in ["TrustPolicyMode::Enforce", "is_authorized_for_role(\"host-identity\"", "identity_provider_root_sha256"]), "separate provider root and signing role must be pinned")
check("broker binds authority policy challenge and host binding", all(x in broker for x in ["policy.authority_key != challenge.authority_key", "challenge.policy_epoch != policy.policy_epoch", "challenge.host_identity_epoch != binding.identity_epoch", "challenge.identity_provider_root_sha256 != self.provider_trust_root_sha256"]), "authority, identity, policy epoch and dual trust roots are compared")
check("broker enforces challenge lifetime, age and adapter deadline", "max_attestation_ttl_ms" in broker and "max_attestation_age_ms" in broker and "challenge.expires_at_unix_ms <= now_unix_ms" in broker and "KF21_PROVIDER_VERIFY_TIMEOUT_MS" in broker and "KF21_REMOTE_SIGN_TIMEOUT_MS" in broker, "stale and overlong challenges fail closed and adapters receive bounded deadlines")
check("broker hashes exact raw evidence before verification", "let evidence_sha256 = sha256_hex(&evidence.bytes)" in broker, "digest binds the exact bytes passed to the provider verifier")
check("broker uses provider metadata returned by native verifier", "provider_id: Some(verified.provider_id)" in broker and "evidence_format: Some(verified.evidence_format)" in broker, "provider identity and evidence format are sourced from the verified result")
check("broker checks serving key and pinned host identity", all(x in broker for x in ["verified.serving_public_key_sha256 != sha256_hex(serving_public_key_hex.as_bytes())", "verified.host_identity_sha256 != binding.host_identity_sha256", "verified.challenge_nonce != challenge.nonce"]), "provider evidence is bound to the challenge and exact serving key")
check("broker checks evidence freshness and challenge expiry", "now_unix_ms.saturating_sub(verified.evidence_issued_at_unix_ms) > max_age.saturating_add(skew)" in broker and "verified.evidence_expires_at_unix_ms > challenge.expires_at_unix_ms" in broker, "expired, aged and challenge-outliving evidence is rejected")
check("broker calls remote signer only after provider verification", broker.index("self.evidence_verifier.verify(evidence, request.clone())") < broker.index("self.remote_signer.sign(") < broker.index("envelope.verify(&self.provider_trust_root"), "signed broker statement is produced after provider checks and then locally verified")
check("broker independently enforces monotonic operation timeouts", all(x in broker for x in ["tokio::time::timeout(", "native evidence verifier exceeded its monotonic operation timeout", "remote signer exceeded its monotonic operation timeout", "last_observed_unix_ms", "clock moved backwards"]), "both async calls have process-monotonic timeouts and shared trusted-clock rollback detection")
check("broker rejects signer key/algorithm mismatches", "envelope.key_id != self.signing_key_id" in broker and 'envelope.alg != "ed25519"' in broker and "is_authorized_for_role(\"host-identity\"" in broker, "KMS/HSM signer cannot substitute an unapproved key")
check("broker has no local private-key fallback in production path", "SigningKey::from_seed" not in broker.split("#[cfg(test)]")[0], "test signer is confined to test code")
check("legacy KF20 and KF21 provider schemas are both verified", "statement.schema != KF20_PROVIDER_IDENTITY_SCHEMA && statement.schema != KF21_PROVIDER_IDENTITY_SCHEMA" in manager, "existing attestations remain readable while v2 proves provenance")
check("KF21 consume path prevents v1 downgrade", '#[cfg(feature = "fleet-attestation-broker")]\n        if verified_identity.provider_evidence.is_none()' in manager, "KF20 v1 is compatibility-only; new KF21 challenge consumption must carry provenance")
check("KF21 v2 requires complete provenance fields", all(f"let {name} = statement.{field}.as_ref().ok_or_else" in manager for name, field in [("provider_id", "provider_id"), ("evidence_format", "evidence_format"), ("evidence_sha256", "evidence_sha256"), ("verifier_id", "verifier_id"), ("verifier_version", "verifier_version")]), "v2 cannot omit signed provenance fields")
check("manager retains provider receipt through trusted consume", "provider_evidence: verified_identity.provider_evidence.clone()" in manager and "provider_evidence" in broker, "verified provenance reaches the durable ledger")
check("PostgreSQL writes and reads every provenance field", all(x in pg for x in ["provider_statement_sha256", "provider_signed_statement", "provider_signature_envelope_json", "evidence_provider_id", "evidence_format", "evidence_sha256", "evidence_verifier_id", "evidence_verifier_version"]), "PostgreSQL adapter preserves all eight KF21 provenance columns")
check("MySQL writes and reads every provenance field", all(x in my for x in ["provider_statement_sha256", "provider_signed_statement", "provider_signature_envelope_json", "evidence_provider_id", "evidence_format", "evidence_sha256", "evidence_verifier_id", "evidence_verifier_version"]), "MySQL adapter preserves all eight KF21 provenance columns")
check("PostgreSQL rejects partially populated provenance on decode", "provider evidence provenance columns are partially populated" in pg, "legacy all-null rows and new all-present rows are distinguished")
check("MySQL rejects partially populated provenance on decode", "provider evidence provenance columns are partially populated" in my, "legacy all-null rows and new all-present rows are distinguished")
check("PostgreSQL all-or-none constraint is null-safe", all(x in pg_up for x in ["provider_statement_sha256 IS NOT NULL", "evidence_provider_id IS NOT NULL", "evidence_format IS NOT NULL", "evidence_sha256 IS NOT NULL", "evidence_verifier_id IS NOT NULL", "evidence_verifier_version IS NOT NULL"]), "SQL CHECK cannot pass with UNKNOWN from a partial NULL tuple")
check("MySQL all-or-none constraint is null-safe", all(x in my_up for x in ["provider_statement_sha256 IS NOT NULL", "evidence_provider_id IS NOT NULL", "evidence_format IS NOT NULL", "evidence_sha256 IS NOT NULL", "evidence_verifier_id IS NOT NULL", "evidence_verifier_version IS NOT NULL"]), "SQL CHECK cannot pass with UNKNOWN from a partial NULL tuple")
check("migration mirrors exactly match pair files", pg_mirror == pg_up and my_mirror == my_up, "canonical dialect migration files are byte-identical to pair sources")
check("migration manifest orders KF21 after KF20", manifest.index('name = "20261126000004_kf20_fleet_host_trust"') < manifest.index('name = "20261126000005_kf21_provider_evidence_provenance"'), "KF21 migration follows KF20")
check("down migrations remove KF21 check and all eight columns", all(x in pg_down for x in ["ck_kf21_provider_evidence_all_or_none", "provider_statement_sha256", "provider_signed_statement", "evidence_verifier_version"]) and all(x in my_down for x in ["ck_kf21_provider_evidence_all_or_none", "provider_statement_sha256", "provider_signed_statement", "evidence_verifier_version"]), "KF21 persistence increment has reversible DDL")
pg_test_section = db_tests.split('mod postgres_tests {', 1)[1].split('mod mysql_tests {', 1)[0]
mysql_test_section = db_tests.split('mod mysql_tests {', 1)[1]
check("DB integration fixture includes signed provider evidence", "provider_evidence: Some(provider_evidence)" in db_tests and "KF21 provider statement, signature and provenance must round-trip through PostgreSQL" in pg_test_section and "KF21 provider statement, signature and provenance must round-trip through MySQL" in mysql_test_section, "each engine asserts its own read-after-write provenance preservation")
check("MySQL guarded runner tests KF21 migration splitting", "the_kf21_mysql_provenance_migration_splits_as_one_alter_statement" in mysql_guard, "the MySQL DDL parser treats the provenance ALTER as one statement")
check("negative broker tests cover bad native evidence and operation deadlines", all(x in broker for x in ["broker_fails_closed_on_wrong_native_evidence_and_policy_root", "broker_rejects_native_verifier_that_returns_after_deadline", "broker_rejects_remote_signer_that_returns_after_deadline", "broker_rejects_trusted_clock_rollback", "broker_rejects_work_when_bounded_evidence_capacity_is_exhausted"]), "wrong evidence, late provider/signer responses, clock rollback and capacity exhaustion are rejected")
check("contract tests cover exact-byte digest, bounds and debug redaction", all(x in contract for x in ["provider_receipt_validates_exact_canonical_statement_and_provenance", "native_evidence_is_bounded_and_debug_redacted"]), "core evidence input and receipt invariants have unit tests")
check("KF21 broker feature is explicit and gated", 'fleet-attestation-broker = ["fleet-trust-enforcement", "dep:tokio"]' in cargo and 'pub mod fleet_attestation_broker;' in lib, "broker is opt-in and does not silently add production adapters")
check("KF21 contracts are exported from crate root", all(x in (ROOT / "platform/eghil-contracts/src/lib.rs").read_text() for x in ["RuntimeProviderIdentityStatement", "RuntimeProviderEvidenceReceipt", "RuntimeNativeHostEvidenceVerifier", "RuntimeFleetAttestationClock", "RuntimeFleetRemoteSigner", "KF21_MAX_CONCURRENT_NATIVE_EVIDENCE"]), "broker and trust manager import the stable contracts API rather than private module paths")
check("CI covers Rust, both SQL dialects and predecessor guards", all(x in workflow for x in [
    "cargo fmt --all -- --check",
    "cargo test --locked -p eghil-runtime-control --features fleet-attestation-broker",
    "cargo clippy --locked -p eghil-runtime-control --features fleet-attestation-broker --all-targets -- -D warnings",
    "cargo check --locked -p adapters --features kf23-key-agent-postgres --all-targets",
    "cargo check --locked -p adapters --features kf23-key-agent-mysql --all-targets",
    "cargo clippy --locked -p adapters --features kf23-key-agent-postgres --all-targets -- -D warnings",
    "cargo clippy --locked -p adapters --features kf23-key-agent-mysql --all-targets -- -D warnings",
    "cargo test --locked -p adapters --features kf23-key-agent-postgres --test kf20_fleet_trust_tests -- --ignored",
    "cargo test --locked -p adapters --features kf23-key-agent-mysql --test kf20_fleet_trust_tests -- --ignored",
    "postgres:16-alpine", "mysql:8.0", "kf20_fleet_trust_tests",
    "kf20_source_guard.py", "kf19_source_guard.py", "kf18_source_guard.py"
]), "workflow defines native compile, tests, lint and live DB jobs across both active database feature paths")
check("provider and signer implementation boundaries are documented", all((ROOT / p).exists() for p in ["KF21-IMPLEMENTATION-REPORT.md", "docs/architecture/KF21-NATIVE-EVIDENCE-BROKER-AND-PROVENANCE.md", "docs/operations/KF21-PROVIDER-ADAPTER-CONTRACT.md", "docs/operations/KF21-KMS-HSM-SIGNER-CONTRACT.md", "docs/operations/KF21-QUALIFICATION-MATRIX.md"]), "architecture, adapters, key custody and acceptance evidence are documented")
check("release signing root is not modified by KF21", "host-identity" not in (ROOT / "trust/release-signing.toml").read_text(), "fleet trust remains separately provisioned from generic release signing")

passed = sum(ok for _, ok, _ in checks)
for name, ok, evidence in checks:
    print(f"[{'PASS' if ok else 'FAIL'}] {name}: {evidence}")
print(f"KF21 SOURCE STATIC GUARD: {passed}/{len(checks)} passed")
print("Evidence class: SOURCE_STATIC_ONLY. This guard does not compile Rust, execute SQL, verify real cloud/TPM evidence or qualify production KMS/HSM infrastructure.")
sys.exit(0 if passed == len(checks) else 1)
