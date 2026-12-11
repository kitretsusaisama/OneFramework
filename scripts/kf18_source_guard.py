#!/usr/bin/env python3
"""KF18 source-contract guard. Static checks only; does not compile Rust or run SQL."""
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
checks = []

def check(name: str, ok: bool, evidence: str) -> None:
    checks.append((name, bool(ok), evidence))

contracts = (ROOT / "platform/eghil-contracts/src/runtime_serving_node.rs").read_text()
reconciler = (ROOT / "platform/eghil-runtime-control/src/distributed_serving.rs").read_text()
serving = (ROOT / "crates/runtime/src/serving/mod.rs").read_text()
port = (ROOT / "crates/runtime/src/serving/port.rs").read_text()
pg_node = (ROOT / "crates/adapters/src/database/postgres/runtime_serving_node.rs").read_text()
my_node = (ROOT / "crates/adapters/src/database/mysql/runtime_serving_node.rs").read_text()
pg_lease = (ROOT / "crates/adapters/src/database/postgres/runtime_serving_admission.rs").read_text()
my_lease = (ROOT / "crates/adapters/src/database/mysql/runtime_serving_admission.rs").read_text()
pg_activation = (ROOT / "crates/adapters/src/database/postgres/runtime_activation.rs").read_text()
my_activation = (ROOT / "crates/adapters/src/database/mysql/runtime_activation.rs").read_text()

base = "20261126000002_kf18_serving_nodes_and_admission_leases"
pg_up = ROOT / f"database/migrations-pairs/{base}.up.sql"
pg_down = ROOT / f"database/migrations-pairs/{base}.down.sql"
my_up = ROOT / f"database/migrations-pairs/{base}.mysql.up.sql"
my_down = ROOT / f"database/migrations-pairs/{base}.mysql.down.sql"

check("typed node state machine and admission lease contracts",
      all(x in contracts for x in ["RuntimeServingNodeIdentity", "RuntimeServingNodeLedger", "RuntimeServingAdmissionLease", "RuntimeServingAdmissionAuthority", "validate_node_transition"]),
      "contract symbols present")
check("failed activation can be superseded but cannot regress",
      "RuntimeServingNodeStatus::Failed => next.next_status == RuntimeServingNodeStatus::Superseded" in contracts and "RuntimeServingNodeStatus::Superseded => false" in contracts,
      "terminal-state edges checked")
check("PostgreSQL node ledger has transactional event/projection and CAS",
      all(x in pg_node for x in ["begin serving node transition", "FOR UPDATE", "append_event", "state_sequence", "request_payload_sha256"]),
      "transaction, row lock, append and idempotency evidence present")
check("MySQL node ledger has transactional event/projection and CAS",
      all(x in my_node for x in ["begin MySQL serving node transition", "FOR UPDATE", "append_event", "state_sequence", "request_payload_sha256"]),
      "transaction, row lock, append and idempotency evidence present")
check("PostgreSQL admission checks head, readiness event and DB-clock expiry",
      all(x in pg_lease for x in ["FOR SHARE", "eghil_runtime_serving_node_events", "clock_timestamp()", "verify_platform_role"]),
      "head/node/event lock and DB clock evidence present")
check("MySQL admission checks head, readiness event and DB-clock expiry",
      all(x in my_lease for x in ["FOR SHARE", "eghil_runtime_serving_node_events", "UTC_TIMESTAMP(6)"]),
      "head/node/event lock and DB clock evidence present")
check("KF17 PostgreSQL commit has incumbent lease barrier",
      "eghil_runtime_serving_admission_leases" in pg_activation and "clock_timestamp()" in pg_activation,
      "commit path counts live leases")
check("KF17 MySQL commit has incumbent lease barrier",
      "eghil_runtime_serving_admission_leases" in my_activation and "UTC_TIMESTAMP(6)" in my_activation,
      "commit path counts live leases")
check("serving request admission checks lease deadline under publication lock",
      "admission_lease_deadline" in serving and "let _gate = self.publication_lock.lock().unwrap();" in serving,
      "request path deadline and shared gate present")
check("KF18 checks actual ServingPlane timeout",
      "config.request_timeout != serving.request_timeout()" in reconciler and "fn request_timeout(&self)" in port,
      "constructor compares actual timeout")
check("lease deadline reserves RPC, request, clock skew and safety margins",
      all(x in serving for x in ["rpc_budget", "request_timeout", "max_clock_skew", "safety_margin"]),
      "all four reserves included")
check("runtime snapshot digest computed from materialized snapshot",
      "materialized.snapshot.hash().as_hex()" in reconciler and "runtime_snapshot_sha256" in reconciler,
      "snapshot hash computed in KF18")
check("generation-bound readiness evidence",
      all(x in reconciler for x in ["serving_generation_id", "canonical_report", "digest_for"]),
      "readiness tied to target, activation and GenerationId")
check("PostgreSQL migration mirror equals paired up migration",
      pg_up.read_text() == (ROOT / f"database/migrations/{base}.sql").read_text(),
      "single-file PG mirror byte-identical")
check("MySQL migration mirror equals paired up migration",
      my_up.read_text() == (ROOT / f"database/migrations-mysql/{base}.sql").read_text(),
      "single-file MySQL mirror byte-identical")
check("migrations include reversible schema and immutable histories",
      all(x in pg_up.read_text() for x in ["eghil_runtime_serving_nodes", "eghil_runtime_serving_node_events", "eghil_runtime_serving_admission_leases", "BEFORE UPDATE OR DELETE"])
      and all(x in my_up.read_text() for x in ["eghil_runtime_serving_nodes", "eghil_runtime_serving_node_events", "eghil_runtime_serving_admission_leases", "BEFORE UPDATE", "BEFORE DELETE"])
      and all(x in pg_down.read_text() for x in ["DROP TABLE"])
      and all(x in my_down.read_text() for x in ["DROP TRIGGER", "DROP TABLE"]),
      "PG/MySQL up/down and append-only mechanisms present")
check("real database regression tests are authored for both drivers",
      all(x in (ROOT / "crates/adapters/tests/kf18_distributed_serving_tests.rs").read_text() for x in ["postgres_commit_waits_for_exact_incumbent_node_admission_lease", "mysql_commit_waits_for_exact_incumbent_node_admission_lease", "#[ignore"]),
      "ignored PG/MySQL lease cutover tests present")

passed = sum(1 for _, ok, _ in checks if ok)
for name, ok, evidence in checks:
    print(f"[{'PASS' if ok else 'FAIL'}] {name}: {evidence}")
print(f"KF18 SOURCE STATIC GUARD: {passed}/{len(checks)} passed")
print("Evidence class: SOURCE_STATIC_ONLY; Rust compilation and live database behavior are not tested by this guard.")
sys.exit(0 if passed == len(checks) else 1)
