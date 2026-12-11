#!/usr/bin/env python3
"""KF20 source-level integrity guard; not a replacement for compilation/live qualification."""
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
checks: list[tuple[str, bool, str]] = []

def check(name: str, ok: bool, evidence: str) -> None:
    checks.append((name, bool(ok), evidence))

contract = (ROOT / "platform/eghil-contracts/src/runtime_fleet_trust.rs").read_text()
contracts_lib = (ROOT / "platform/eghil-contracts/src/lib.rs").read_text()
manager = (ROOT / "platform/eghil-runtime-control/src/fleet_trust.rs").read_text()
manager_lib = (ROOT / "platform/eghil-runtime-control/src/lib.rs").read_text()
pg = (ROOT / "crates/adapters/src/database/postgres/runtime_fleet_trust.rs").read_text()
my = (ROOT / "crates/adapters/src/database/mysql/runtime_fleet_trust.rs").read_text()
pg_admission = (ROOT / "crates/adapters/src/database/postgres/runtime_serving_admission.rs").read_text()
my_admission = (ROOT / "crates/adapters/src/database/mysql/runtime_serving_admission.rs").read_text()
pg_activation = (ROOT / "crates/adapters/src/database/postgres/runtime_activation.rs").read_text()
my_activation = (ROOT / "crates/adapters/src/database/mysql/runtime_activation.rs").read_text()
pg_up = (ROOT / "database/migrations-pairs/20261126000004_kf20_fleet_host_trust.up.sql").read_text()
pg_down = (ROOT / "database/migrations-pairs/20261126000004_kf20_fleet_host_trust.down.sql").read_text()
my_up = (ROOT / "database/migrations-pairs/20261126000004_kf20_fleet_host_trust.mysql.up.sql").read_text()
my_down = (ROOT / "database/migrations-pairs/20261126000004_kf20_fleet_host_trust.mysql.down.sql").read_text()
manifest = (ROOT / "database/migrations-pairs/manifest.toml").read_text()
splitter = (ROOT / "crates/adapters/src/database/mysql/guarded.rs").read_text()

check("shared KF20 contracts are exported", all(x in contracts_lib for x in ["RuntimeFleetTrustPolicy", "RuntimeFleetAttestationChallenge", "RuntimeFleetExpectedHostIdentityBinding", "RuntimeHostIdentityProof", "KF20_PROVIDER_IDENTITY_SCHEMA"]) and "pub struct RuntimeHostAttestationStatement" in contract, "policy, challenge, exact statements, identity bindings and proof contract are public")
check("policy pins two independent roots", all(x in contract for x in ["trust_root_sha256", "identity_provider_root_sha256"]) and "identity_provider_root_sha256" in pg and "identity_provider_root_sha256" in my, "serving-host and host-identity broker trust-root digests are durable")
check("immutable policy events pin both trust roots", "identity_provider_root_sha256 CHAR(64) NOT NULL" in pg_up and "UNIQUE(authority_key, policy_epoch, trust_root_sha256, identity_provider_root_sha256)" in pg_up and "uq_kf20_policy_roots" in my_up and "provider_digest!=policy.identity_provider_root_sha256" in my, "immutable history and challenge foreign keys bind the exact root pair")
check("protocol and bounded attestation lifetime are enforced", all(x in contract for x in ["KF20_MIN_SERVING_PROTOCOL_VERSION", "max_attestation_ttl_ms", "max_attestation_age_ms", "clock_skew_allowance_ms"]), "protocol floor and bounded TTL, age and skew policy")
check("single-use challenge carries identity epoch and nonce", all(x in contract for x in ["host_identity_epoch", "challenge_id", "nonce"]) and "consumed_at IS NULL" in pg and "consumed_at IS NULL" in my, "challenge identity is persisted and read only before consumption")
check("host statement requires strict schema", "deny_unknown_fields" in contract and "KF20_HOST_ATTESTATION_SCHEMA" in contract, "unknown host-attestation fields are rejected")
check("provider statement uses strict schema", ("deny_unknown_fields" in contract or "deny_unknown_fields" in manager) and "KF20_PROVIDER_IDENTITY_SCHEMA" in manager, "strict typed contract rejects unknown broker-attestation fields")
check("serving signature requires serving-host role", 'is_authorized_for_role("serving-host"' in manager and "envelope.verify(&self.trust_root" in manager, "serving signer must be trusted and unrevoked")
check("provider signature requires host-identity role", 'is_authorized_for_role("host-identity"' in manager and "self.trust_root.verify" not in manager, "provider broker key is explicitly role-authorized and verified")
check("record-only mode is refused", "policy_mode() != TrustPolicyMode::Enforce" in manager, "both manager and provider verifier require enforcement roots")
check("identity evidence is cryptographically bound", all(x in manager for x in ["challenge_nonce", "serving_public_key_sha256", "identity_epoch", "serving_key_id"]), "nonce, host identity epoch and serving key digest are provider-bound")
check("expected host identity is operator-pinned", all(x in contract for x in ["RuntimeFleetExpectedHostIdentityBinding", "host_identity_issuer", "host_identity_sha256"]), "stable opaque identity is bound to node ID and monotonic epoch")
check("expected host identity is event-backed", all(x in pg_up for x in ["eghil_runtime_fleet_expected_host_identities", "eghil_runtime_fleet_expected_host_identity_events", "ENABLE ROW LEVEL SECURITY"]) and all(x in my_up for x in ["eghil_runtime_fleet_expected_host_identities", "eghil_runtime_fleet_expected_host_identity_events", "ENGINE=InnoDB"]), "projection and append-only event history exist in both dialects")
check("identity history and projection are reconciled", all(x in pg for x in ["verify_identity_history", "MIN(identity_epoch)", "MAX(identity_epoch)", "projection differs from its immutable event"]) and all(x in my for x in ["verify_identity_history", "MIN(identity_epoch)", "MAX(identity_epoch)", "projection differs from immutable event"]), "count/range/latest event integrity checks")
check("identity remap waits for prior live admission lease", "lease_expires_at>clock_timestamp()" in pg and "lease_expires_at>UTC_TIMESTAMP(6)" in my and "cannot be rebound while" in pg and "cannot be rebound while" in my, "operator cannot remap host while earlier process still holds a lease")
check("database challenge issue binds current identity epoch", "current_binding=decode_binding" in pg and "Self::i64(c.host_identity_epoch" in pg and "verify_identity_history(&mut tx,&current_binding)" in pg and "verify_identity_history(&mut tx,&binding)" in my and "binding.identity_epoch!=c.host_identity_epoch" in my, "DB verifies challenge identity epoch and reconciles mapping history")
check("challenge is pinned to policy epoch and both trust roots", all(x in contract for x in ["policy_epoch: u64", "trust_root_sha256: String", "identity_provider_root_sha256: String"]) and "c.policy_epoch != policy.policy_epoch" in pg and "c.policy_epoch!=p.policy_epoch" in my and "challenge_policy_epoch" in pg and "challenge_provider_root" in my and "fk_kf20_challenge_policy_event" in my_up, "policy/key rotation invalidates all previously issued challenges")
check("challenge issuance snapshot cannot be mutated after insert", all(x in pg_up for x in ["NEW.policy_epoch <> OLD.policy_epoch", "NEW.trust_root_sha256 <> OLD.trust_root_sha256", "NEW.identity_provider_root_sha256 <> OLD.identity_provider_root_sha256"]) and all(x in my_up for x in ["NEW.policy_epoch <> OLD.policy_epoch", "NEW.trust_root_sha256 <> OLD.trust_root_sha256", "NEW.identity_provider_root_sha256 <> OLD.identity_provider_root_sha256"]), "single-use challenge consume trigger only permits changing consumed_at")
check("database receipt consume binds current identity epoch and identity", "r.host_identity_epoch" in pg and "r.host_identity_epoch" in my and "identity_digest!=r.host_identity_sha256" in pg and "identity_digest!=r.host_identity_sha256" in my, "transaction checks receipt identity against current mapping")
check("receipt validates exact signed bytes", all(x in contract for x in ["sha256_lower_hex(&self.signed_statement)", "receipt fields differ from the exact signed host-attestation statement", "signature envelope does not match"]), "digest, duplicated claims and envelope key ID are checked")
check("PostgreSQL and MySQL admission require current identity binding", all(x in pg_admission for x in ["eghil_runtime_fleet_expected_host_identities", "eb.identity_epoch=a.host_identity_epoch", "eb.host_identity_sha256=a.host_identity_sha256"]) and all(x in my_admission for x in ["eghil_runtime_fleet_expected_host_identities", "eb.identity_epoch=a.host_identity_epoch", "eb.host_identity_sha256=a.host_identity_sha256"]), "stale/misbound host proofs cannot admit traffic")
check("PostgreSQL and MySQL activation cutover require trusted enrolled fleet", all(x in pg_activation for x in ["untrusted_enrolled", "eghil_runtime_fleet_expected_host_identities", "eb.identity_epoch=a.host_identity_epoch"]) and all(x in my_activation for x in ["untrusted_enrolled", "eghil_runtime_fleet_expected_host_identities", "eb.identity_epoch=a.host_identity_epoch"]), "KF17 commit barrier checks current identity epoch and trust policy")
check("PostgreSQL policy and receipt tables have platform RLS", all(x in pg_up for x in ["FORCE ROW LEVEL SECURITY", "eghil_platform", "host_identity_epoch", "trg_kf20_host_identity_events_immutable"]), "trust data and identity history are platform-only and immutable")
check("MySQL policy and receipt tables are InnoDB and append-only", all(x in my_up for x in ["ENGINE=InnoDB", "trg_kf20_expected_host_events_no_update", "trg_kf20_expected_host_events_no_delete", "trg_kf20_attestations_no_update"]), "InnoDB and immutable trigger coverage")
check("MySQL delimiter-aware runner handles compound statements", all(x in splitter for x in ["DELIMITER", "let mut delimiter", "the_splitter_honors_mysql_delimiter_directives_and_compound_triggers"]) and "the_kf20_mysql_pair_has_one_statement_per_trigger" in splitter, "compound SQL trigger bodies remain one migration statement")
check("both migration mirrors exactly match pair sources", (ROOT / "database/migrations/20261126000004_kf20_fleet_host_trust.sql").read_text() == pg_up and (ROOT / "database/migrations-mysql/20261126000004_kf20_fleet_host_trust.sql").read_text() == my_up, "canonical PostgreSQL/MySQL migration files match registered pair")
check("migration is ordered after KF19", manifest.index('name = "20261126000003_kf19_serving_fleet_membership"') < manifest.index('name = "20261126000004_kf20_fleet_host_trust"'), "KF20 follows KF19")
check("down migration drops dependent tables in safe order", pg_down.index("DROP TABLE IF EXISTS eghil_runtime_fleet_attestation_challenges") < pg_down.index("DROP TABLE IF EXISTS eghil_runtime_fleet_expected_host_identity_events") and my_down.index("DROP TABLE IF EXISTS eghil_runtime_fleet_attestation_challenges") < my_down.index("DROP TABLE IF EXISTS eghil_runtime_fleet_expected_host_identity_events"), "challenge/attestation dependencies are dropped before identity history")
check("production release trust root is not silently modified", 'mode = "record-only"' in (ROOT / "trust/release-signing.toml").read_text() and "serving-host" not in (ROOT / "trust/release-signing.toml").read_text(), "KF20 production root must be separately provisioned; global release root untouched")
check("production root examples are unusable placeholders", all(x in (ROOT / f"trust/{name}").read_text() for name in ["fleet-serving-host.production.example.toml", "fleet-identity-provider.production.example.toml"] for x in ["REPLACE_WITH_REVIEWED", "REPLACE_WITH_64_LOWERCASE_HEX"]), "no sample key is treated as a real production credential")
check("KF20 DB tests are present for both engines", all(x in (ROOT / "crates/adapters/tests/kf20_fleet_trust_tests.rs").read_text() for x in ['#[cfg(feature = "postgres")]', '#[cfg(feature = "mysql")]', "#[ignore", "stale identity epoch must not issue a challenge", "stale trust policy epoch must not issue a challenge", "concurrent challenge consumption must commit exactly one receipt", "challenge created under previous policy roots must not be consumed"]), "ignored-by-default live DB tests exercise policy rotation, identity CAS, stale receipt rejection and single-use consumption")
check("trust ledger requires a dedicated verifier principal", "eghil_trust_verifier" in (ROOT / "crates/adapters/src/database/postgres/runtime_fleet_trust.rs").read_text() and "eghil_trust_verifier" in (ROOT / "crates/adapters/src/database/mysql/runtime_fleet_trust.rs").read_text() and "eghil_trust_verifier" in (ROOT / "database/roles.sql").read_text(), "ordinary platform credentials cannot persist attestation receipts")
check("platform admission has read-only trust visibility", "GRANT SELECT ON eghil_runtime_fleet_trust_policies" in pg_up and "GRANT SELECT, INSERT, UPDATE ON eghil_runtime_fleet_trust_policies" in pg_up and "kf20_host_attestations_read" in pg_up, "platform may inspect trust evidence but verifier principal alone can write it")
check("canonical signed JSON bytes are enforced", "canonical_statement != proof.signed_statement" in manager and "canonical_statement != signed_statement" in manager and "canonical_statement != self.signed_statement" in contract, "broker and serving statements reject alternate byte encodings")
check("crypto negative tests reject record-only and wrong-role roots", "record_only_root" in manager and "wrong_role_root" in manager and "pretty-printed/noncanonical JSON must be rejected" in manager, "valid signatures are insufficient without enforcing mode, role and canonical bytes")
check("trust mutations require an explicit admin authorization provider", all(x in contract for x in ["RuntimeFleetTrustAdminAction", "RuntimeFleetTrustAdminContext", "RuntimeFleetTrustAdminAuthorizer", "signed_authorization"]) and all(x in manager for x in ["admin_authorizer: Arc<dyn RuntimeFleetTrustAdminAuthorizer>", "admin_context.validate(now_unix_ms)", "self.admin_authorizer.authorize("]) and "allow-all" in contract, "policy initialization/rotation and host identity bind/rebind have no default allow path")
check("concurrent challenge race asserts exactly one persisted receipt", (ROOT / "crates/adapters/tests/kf20_fleet_trust_tests.rs").read_text().count("exactly one immutable receipt row must exist") == 2, "PostgreSQL and MySQL races assert one successful consume and one persisted receipt")
check("dedicated verifier grants are provisioned for MySQL", (ROOT / "database/provisioning/mysql_kf20_trust_verifier.sql").exists() and all(x in (ROOT / "database/provisioning/mysql_kf20_trust_verifier.sql").read_text() for x in ["eghil_trust_verifier", "eghil_platform", "INJECT_FROM_SECRET_MANAGER", "eghil_runtime_fleet_host_attestations"]), "least-privilege MySQL verifier/platform grant template exists")
check("DB tests verify no platform policy/challenge privilege", all(x in (ROOT / "crates/adapters/tests/kf20_fleet_trust_tests.rs").read_text() for x in ["platform_can_update_policy", "platform_can_read_challenges", "platform_update_policy_grants", "platform_challenge_select_grants"]), "both DB dialects test platform cannot rotate policy or read challenges")
workflow_text = (ROOT / ".github/workflows/kf20-production-qualification.yml").read_text()
check("CI qualifies both database engines and native Rust targets", all(x in workflow_text for x in [
    "postgres:16-alpine", "mysql:8.0",
    "cargo check --locked -p adapters --features kf23-key-agent-postgres --all-targets",
    "cargo check --locked -p adapters --features kf23-key-agent-mysql --all-targets",
    "cargo clippy --locked -p adapters --features kf23-key-agent-postgres --all-targets -- -D warnings",
    "cargo clippy --locked -p adapters --features kf23-key-agent-mysql --all-targets -- -D warnings",
    "cargo test --locked -p adapters --features kf23-key-agent-postgres --test kf20_fleet_trust_tests -- --ignored",
    "cargo test --locked -p adapters --features kf23-key-agent-mysql --test kf20_fleet_trust_tests -- --ignored",
]), "workflow provisions disposable PostgreSQL/MySQL and compiles, lints and runs KF20 trust tests through the active driver feature graph")
check("operational qualification and security docs are present", all((ROOT / x).exists() for x in ["KF20-IMPLEMENTATION-REPORT.md", "docs/architecture/KF20-PRODUCTION-QUALIFICATION-AND-FLEET-TRUST.md", "docs/operations/KF20-TRUST-BOOTSTRAP-AND-ROLLOUT.md", "docs/operations/KF20-PRODUCTION-QUALIFICATION.md", "docs/operations/KF20-SECURITY-OPERATIONS.md"]), "architecture, key bootstrap, rollout, test matrix and threat model")

passed = sum(ok for _, ok, _ in checks)
for name, ok, evidence in checks:
    print(f"[{'PASS' if ok else 'FAIL'}] {name}: {evidence}")
print(f"KF20 SOURCE STATIC GUARD: {passed}/{len(checks)} passed")
print("Evidence class: SOURCE_STATIC_ONLY. This script does not compile Rust, execute SQL, verify cryptographic signatures, query cloud/TPM evidence or qualify real multi-host behavior.")
sys.exit(0 if passed == len(checks) else 1)
