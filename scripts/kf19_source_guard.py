#!/usr/bin/env python3
"""KF19 static source guard. It does not compile Rust or execute SQL/database tests."""
from pathlib import Path
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
checks: list[tuple[str, bool, str]] = []

def check(name: str, ok: bool, evidence: str) -> None:
    checks.append((name, bool(ok), evidence))

contract = (ROOT / "platform/eghil-contracts/src/runtime_serving_fleet.rs").read_text()
contracts_lib = (ROOT / "platform/eghil-contracts/src/lib.rs").read_text()
reconciler = (ROOT / "platform/eghil-runtime-control/src/distributed_serving.rs").read_text()
fleet_manager = (ROOT / "platform/eghil-runtime-control/src/fleet_management.rs").read_text()
control_lib = (ROOT / "platform/eghil-runtime-control/src/lib.rs").read_text()
control_cargo = (ROOT / "platform/eghil-runtime-control/Cargo.toml").read_text()
control_features = tomllib.loads(control_cargo).get("features", {})
pg = (ROOT / "crates/adapters/src/database/postgres/runtime_serving_fleet.rs").read_text()
my = (ROOT / "crates/adapters/src/database/mysql/runtime_serving_fleet.rs").read_text()
pg_lease = (ROOT / "crates/adapters/src/database/postgres/runtime_serving_admission.rs").read_text()
my_lease = (ROOT / "crates/adapters/src/database/mysql/runtime_serving_admission.rs").read_text()
pg_activation = (ROOT / "crates/adapters/src/database/postgres/runtime_activation.rs").read_text()
my_activation = (ROOT / "crates/adapters/src/database/mysql/runtime_activation.rs").read_text()
pg_up_path = ROOT / "database/migrations-pairs/20261126000003_kf19_serving_fleet_membership.up.sql"
pg_down_path = ROOT / "database/migrations-pairs/20261126000003_kf19_serving_fleet_membership.down.sql"
my_up_path = ROOT / "database/migrations-pairs/20261126000003_kf19_serving_fleet_membership.mysql.up.sql"
my_down_path = ROOT / "database/migrations-pairs/20261126000003_kf19_serving_fleet_membership.mysql.down.sql"
pg_up, pg_down = pg_up_path.read_text(), pg_down_path.read_text()
my_up, my_down = my_up_path.read_text(), my_down_path.read_text()
tests = (ROOT / "crates/adapters/tests/kf19_serving_fleet_tests.rs").read_text()
manifest = (ROOT / "database/migrations-pairs/manifest.toml").read_text()

check("shared fleet authority contract exported",
      all(token in contract for token in ["RuntimeServingFleetAuthority", "RuntimeFleetMemberRecord", "RuntimeFleetMembershipTransition", "RuntimeServingFleetStatus"])
      and "pub mod runtime_serving_fleet;" in contracts_lib,
      "KF19 shared contracts are in the public crate surface")
check("all fleet lifecycle states declared",
      all(f"{state}," in contract for state in ["Expected", "Enrolled", "Serving", "Draining", "Drained", "Retired", "Quarantined"]),
      "expected/enrolled/serving/drain/retire/quarantine states present")
check("protocol floor and SQL integer range checked",
      "KF19_SERVING_PROTOCOL_VERSION: u32 = 19" in contract and "protocol version exceeds database INTEGER range" in contract,
      "protocol is versioned and bounded before database conversion")
check("fleet inventory digest is stable, sorted and duplicate-safe",
      all(token in contract for token in ["rows.sort_by", "duplicate node ids", "eghil-kf19-fleet-roster/v1"]),
      "stable node IDs sorted and duplicates rejected")
check("membership state transitions are monotonic and CAS-bound",
      all(token in contract for token in ["expected_membership_epoch", "illegal KF19 fleet member transition", "Retired => false", "can change only when enrolling after a durable drained state"]),
      "terminal states, epoch compare-and-swap and incarnation rules exist")
check("quarantine preserves the targeted process incarnation",
      "RuntimeFleetMemberStatus::Drained | RuntimeFleetMemberStatus::Quarantined)" in contract,
      "a quarantine command cannot silently retarget a different process incarnation")
check("drain preserves enrolled protocol/capability evidence",
      "drain transitions must preserve the enrolled protocol and capability evidence" in contract,
      "Draining/Drained cannot erase enrolled evidence")
check("PostgreSQL member authority is transactional and idempotent",
      all(token in pg for token in ["begin KF19 member transition", "FOR UPDATE", "request_payload_sha256", "append immutable KF19 member event"]),
      "transaction lock, operation digest and append-only event write found")
check("MySQL member authority is transactional and idempotent",
      all(token in my for token in ["begin KF19 member transition", "FOR UPDATE", "request_payload_sha256", "append KF19 member event"]),
      "InnoDB transaction lock, operation digest and event write found")
check("PostgreSQL projection is checked against complete immutable history",
      all(token in pg for token in ["verify_member_event_tx", "MIN(node_membership_epoch)", "latest immutable KF19 member event", "does not match its latest immutable event"]),
      "continuity and latest event/projection equality checks found")
check("MySQL projection is checked against complete immutable history",
      all(token in my for token in ["verify_member_event_tx", "MIN(node_membership_epoch)", "latest immutable KF19 member event", "does not match its latest immutable event"]),
      "continuity and latest event/projection equality checks found")
check("PostgreSQL fleet head is checked against contiguous cross-table event history",
      "COUNT(DISTINCT fleet_epoch)" in pg and "contiguous immutable fleet-event history" in pg,
      "head epoch cannot silently move without a complete member/seal event sequence")
check("MySQL fleet head is checked against contiguous cross-table event history",
      "COUNT(DISTINCT fleet_epoch)" in my and "contiguous immutable fleet-event history" in my,
      "MySQL head epoch cannot silently move without a complete member/seal event sequence")
check("PostgreSQL quarantine preserves the outstanding lease deadline",
      "RuntimeFleetMemberStatus::Quarantined =>" in pg and "Do not shorten an already-issued DB lease" in pg,
      "quarantine blocks renewals without erasing the expiry that bounds local ingress")
check("MySQL quarantine preserves the outstanding lease deadline",
      "RuntimeFleetMemberStatus::Quarantined=>" in my and "Preserve the outstanding DB lease expiry" in my,
      "MySQL quarantine blocks renewals without erasing the local-deadline safety bound")
check("PostgreSQL sealed head is checked against immutable head event",
      "verify KF19 head seal event" in pg and "latest immutable inventory event" in pg,
      "seal status and persisted inventory digest reconciled with latest head event")
check("MySQL sealed head is checked against immutable head event",
      "verify KF19 head seal event" in my and "latest immutable inventory event" in my,
      "seal status and persisted inventory digest reconciled with latest head event")
check("PostgreSQL seal verifies serving evidence and live lease",
      all(token in pg for token in ["legacy_bridge_sealed", "inventory_attested", "live admission lease", "FOR UPDATE"]),
      "transactional seal and re-attestation code present")
check("MySQL seal verifies serving evidence and live lease",
      all(token in my for token in ["legacy_bridge_sealed", "inventory_attested", "live KF18 serving evidence", "FOR UPDATE"]),
      "InnoDB seal and re-attestation code present")
check("legacy bridge seal timestamp is immutable across re-attestation (PostgreSQL)",
      "sealed_at=COALESCE(sealed_at,clock_timestamp())" in pg,
      "re-attestation records a new append-only head event without rewriting original retirement time")
check("legacy bridge seal timestamp is immutable across re-attestation (MySQL)",
      "sealed_at=COALESCE(sealed_at,UTC_TIMESTAMP(6))" in my,
      "MySQL re-attestation preserves the original legacy retirement timestamp")
check("KF19 sealed admission blocks stale roster digests (PostgreSQL)",
      "sealed && !inventory_complete" in pg_lease and "inventory is re-attested" in pg_lease,
      "new acquire/renew path rejects stale roster after seal")
check("KF19 sealed admission blocks stale roster digests (MySQL)",
      "sealed && !inventory_complete" in my_lease and "inventory is re-attested" in my_lease,
      "new acquire/renew path rejects stale roster after seal")
check("KF19 PostgreSQL admission always requires exact fleet membership",
      "require_serving" in pg_lease and "SELECT status,node_incarnation_id,protocol_version,membership_epoch" in pg_lease and "requires an initialized authoritative fleet head" in pg_lease,
      "acquire requires Enrolled/Serving; renew requires Serving; transition serializes on fleet-head lock")
check("KF19 MySQL admission always requires exact fleet membership",
      "require_serving" in my_lease and "SELECT status,node_incarnation_id,protocol_version,membership_epoch" in my_lease and "requires an initialized authoritative fleet head" in my_lease,
      "acquire requires Enrolled/Serving; renew requires Serving; transition serializes on fleet-head lock")
check("KF19 admission verifies immutable membership history before granting lease (PostgreSQL)",
      "immutable membership-event continuity" in pg_lease and "does not match its latest immutable event" in pg_lease,
      "direct projection tampering cannot be treated as authoritative admission state")
check("KF19 admission verifies immutable membership history before granting lease (MySQL)",
      "immutable membership-event continuity" in my_lease and "does not match its latest immutable event" in my_lease,
      "direct projection tampering cannot be treated as authoritative admission state")
check("KF19 preflight eligibility verifies immutable membership history and roster integrity (PostgreSQL)",
      "let status = Self::read_status_tx(&mut tx,authority_key).await?" in pg
      and "let member = Self::read_member_tx(&mut tx,authority_key,node_id).await?" in pg,
      "preflight checks sealed roster digest and member projection against immutable history under the fleet-head lock")
check("KF19 preflight eligibility verifies immutable membership history and roster integrity (MySQL)",
      "Self::read_status_tx(&mut tx,authority).await?" in my
      and "Self::read_member_tx(&mut tx,authority,node).await?" in my,
      "MySQL preflight checks sealed roster digest and member projection against immutable history under the fleet-head lock")
check("KF19 sealed-but-incomplete head is a representable blocking state in PostgreSQL",
      "inventory_complete = FALSE AND inventory_sha256 IS NULL" in pg_up and "inventory_complete = TRUE AND inventory_sha256 IS NOT NULL" not in pg_up,
      "database check constraint permits safe roster invalidation pending re-attestation")
check("KF19 sealed-but-incomplete head is a representable blocking state in MySQL",
      "inventory_complete=FALSE AND inventory_sha256 IS NULL" in my_up and "inventory_complete=TRUE AND inventory_sha256 REGEXP" not in my_up,
      "database check constraint permits safe roster invalidation pending re-attestation")
check("KF19 existing KF18 DB regression tests enroll before lease acquisition",
      "enroll_fleet_member(&fleet" in (ROOT / "crates/adapters/tests/kf18_distributed_serving_tests.rs").read_text()
      and "mark_fleet_serving(&fleet" in (ROOT / "crates/adapters/tests/kf18_distributed_serving_tests.rs").read_text(),
      "KF18 admission tests now exercise the integrated KF19 enrollment contract")
check("KF19 node eligibility is checked in reconciler",
      "assert_node_eligible(&self.authority_key, &self.node_id, self.node_incarnation_id)" in reconciler,
      "serving reconciliation checks exact fleet membership")
check("Drained members require explicit operator re-enrollment",
      "cannot undo an operator drain" in reconciler and "Drained => Enrolled" not in reconciler,
      "the serving reconciler will not silently re-open a drained member")
check("privileged fleet-management facade exposes explicit enrollment/drain/retire/seal operations",
      all(token in fleet_manager for token in ["declare_expected", "pub async fn enroll", "pub async fn begin_drain", "pub async fn confirm_drained", "pub async fn quarantine", "pub async fn retire", "pub async fn seal_reviewed_inventory"])
      and "pub use fleet_management::RuntimeFleetManager" in control_lib
      and "fleet-management" in control_cargo,
      "typed privileged application facade is available behind an explicit feature")
check("fleet Serving status is coupled to KF18 serving lease",
      "ensure_fleet_serving().await" in reconciler and "live admission lease" in pg and "live admission lease" in my,
      "fleet Serving projection follows KF18 durable serving acknowledgement")
check("KF17 PostgreSQL commit locks and enforces KF19 fleet barrier",
      all(token in pg_activation for token in ["KF19 fleet barrier", "FOR UPDATE", "inventory_complete", "status NOT IN ('enrolled','drained','retired')"]),
      "activation commit cannot cross an incomplete or unsafe sealed fleet")
check("KF17 MySQL commit locks and enforces KF19 fleet barrier",
      all(token in my_activation for token in ["KF19 fleet barrier", "FOR UPDATE", "inventory_complete", "status NOT IN ('enrolled','drained','retired')"]),
      "MySQL activation commit mirrors the fleet safety barrier")
check("legacy ServingBridge is an explicit opt-in only",
      "legacy-serving-bridge = [\"serving-bridge\"]" in control_cargo
      and '#[cfg(feature = "legacy-serving-bridge")]' in control_lib
      and '#[cfg(feature = "serving-bridge")]\npub mod serving_bridge;' not in control_lib,
      "default KF19 serving feature no longer exports process-local bridge")
check("legacy bridge tests require explicit migration feature",
      '#![cfg(feature = "legacy-serving-bridge")]' in (ROOT / "platform/eghil-runtime-control/tests/serving_bridge_tests.rs").read_text()
      and "serving-bridge" in control_features.get("legacy-serving-bridge", [])
      and {"legacy-serving-bridge", "runtime/http", "dep:reqwest"}.issubset(set(control_features.get("serving-bridge-http", []))),
      "test-only/controlled compatibility is explicit; HTTP qualification also enables its reqwest test client")
check("PostgreSQL paired and mirror migrations match",
      pg_up == (ROOT / "database/migrations/20261126000003_kf19_serving_fleet_membership.sql").read_text(),
      "PG paired up migration equals the deployable single-file mirror")
check("MySQL paired and mirror migrations match",
      my_up == (ROOT / "database/migrations-mysql/20261126000003_kf19_serving_fleet_membership.sql").read_text(),
      "MySQL paired up migration equals the deployable single-file mirror")
check("PostgreSQL migration has RLS, grants and append-only history",
      all(token in pg_up for token in ["ENABLE ROW LEVEL SECURITY", "FORCE ROW LEVEL SECURITY", "eghil_platform", "BEFORE UPDATE OR DELETE"]),
      "platform-only policy and immutable event triggers found")
check("MySQL migration has InnoDB and append-only triggers",
      all(token in my_up for token in ["ENGINE=InnoDB", "BEFORE UPDATE", "BEFORE DELETE"]),
      "transactional tables and append-only triggers found")
check("both migration dialects have reversible down files",
      all(token in pg_down for token in ["DROP TABLE", "DROP TRIGGER"])
      and all(token in my_down for token in ["DROP TABLE", "DROP TRIGGER"]),
      "down migrations remove KF19 objects and triggers")
check("migration registry includes KF17/KF18/KF19 order",
      all(manifest.index(f'name = "{name}"') < manifest.index(f'name = "{next_name}"')
          for name, next_name in [("20261126000001_kf17_runtime_activation_authority", "20261126000002_kf18_serving_nodes_and_admission_leases"),
                                  ("20261126000002_kf18_serving_nodes_and_admission_leases", "20261126000003_kf19_serving_fleet_membership")]),
      "migration registry is monotonic")
check("PostgreSQL and MySQL integration tests include roster re-attestation",
      all(token in tests for token in ["#[cfg(feature=\"postgres\")]", "#[cfg(feature=\"mysql\")]", "#[ignore", "stale sealed inventory must block lease renewal", "inventory_complete", "inventory_attested"]),
      "live DB tests cover initial seal, roster mutation, re-attestation and commit/drain barrier")
check("architecture, rollout and failure qualification docs exist",
      all((ROOT / path).exists() for path in [
          "docs/architecture/KF19-FLEET-MEMBERSHIP-AND-LEGACY-RETIREMENT.md",
          "docs/operations/KF19-ROLLOUT-AND-LEGACY-RETIREMENT.md",
          "docs/operations/KF19-DISTRIBUTED-FAILURE-QUALIFICATION.md"]),
      "operational controls and outstanding fault tests documented")

passed = sum(ok for _, ok, _ in checks)
for name, ok, evidence in checks:
    print(f"[{'PASS' if ok else 'FAIL'}] {name}: {evidence}")
print(f"KF19 SOURCE STATIC GUARD: {passed}/{len(checks)} passed")
print("Evidence class: SOURCE_STATIC_ONLY. Rust compilation, migration execution, live database semantics and distributed fault behaviour are not tested by this guard.")
sys.exit(0 if passed == len(checks) else 1)
