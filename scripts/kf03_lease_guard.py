#!/usr/bin/env python3
"""Source-level structural guard for KF-03 durable job lease renewal.

This guard does not replace Rust compilation, database migration tests,
linearizability testing or production qualification. It distinguishes source
contracts that are present from intentionally open rollout/verification gates.

Exit codes: 0 = source contracts present (phase still in progress);
1 = one or more required source contracts are missing; 2 = audit error.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import shutil
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

SCHEMA_VERSION = 1
SKIP_DIRS = {".git", "target", "node_modules", ".venv", "venv", "__pycache__"}


@dataclass(frozen=True)
class Finding:
    code: str
    severity: str
    subject: str
    message: str


def read(root: Path, relative: str) -> str:
    path = root / relative
    return path.read_text(encoding="utf-8") if path.is_file() else ""


def fingerprint(root: Path) -> str:
    digest = hashlib.sha256()
    paths: list[Path] = []
    for current, dirs, names in __import__("os").walk(root):
        dirs[:] = sorted(name for name in dirs if name not in SKIP_DIRS)
        for name in names:
            path = Path(current) / name
            if path.is_file() and not path.name.endswith("_CONTRACT_REPORT.json"):
                paths.append(path)
    for path in sorted(paths, key=lambda p: p.relative_to(root).as_posix()):
        rel = path.relative_to(root).as_posix().encode()
        data = path.read_bytes()
        digest.update(len(rel).to_bytes(8, "big")); digest.update(rel)
        digest.update(len(data).to_bytes(8, "big")); digest.update(data)
    return digest.hexdigest()


def function_body(source: str, signature: str, next_signature: str) -> str:
    start = source.find(signature)
    if start < 0:
        return ""
    end = source.find(next_signature, start + len(signature))
    return source[start:] if end < 0 else source[start:end]


def audit(root: Path) -> dict[str, Any]:
    root = root.resolve()
    findings: list[Finding] = []

    def require(code: str, ok: bool, subject: str, message: str) -> None:
        findings.append(Finding(code, "PASS" if ok else "BLOCKER", subject, message))

    def warning(code: str, subject: str, message: str) -> None:
        findings.append(Finding(code, "WARNING", subject, message))

    jobs = read(root, "platform/eghil-jobs/src/lib.rs")
    engine = read(root, "platform/eghil-jobs/src/engine_adapter.rs")
    broker = read(root, "platform/eghil-jobs/src/claim_broker.rs")
    pg = read(root, "crates/adapters/src/database/postgres/jobstore.rs")
    mysql = read(root, "crates/adapters/src/database/mysql/jobstore.rs")
    pg_migration = read(root, "database/migrations/20261120000002_durable_job_lease_expiry.sql")
    pg_up = read(root, "database/migrations-pairs/20261120000002_durable_job_lease_expiry.up.sql")
    pg_down = read(root, "database/migrations-pairs/20261120000002_durable_job_lease_expiry.down.sql")
    mysql_migration = read(root, "database/migrations-mysql/20261120000002_durable_job_lease_expiry.sql")

    require(
        "KF03-SRC-001",
        "pub lease_expires_at: Option<OffsetDateTime>" in jobs
        and "#[serde(default, with = \"time::serde::iso8601::option\")]" in jobs,
        "durable job lease-expiry model",
        "DurableJob persists an optional, backwards-compatible lease expiry field.",
    )
    require(
        "KF03-SRC-002",
        "pub const MAX_CLAIM_LEASE_SECS: u64 = DEFAULT_CLAIM_LEASE_SECS;" in jobs
        and "fn validate_lease_request" in jobs
        and "lease_secs == 0 || lease_secs > MAX_CLAIM_LEASE_SECS" in jobs,
        "bounded lease duration",
        "Lease duration is constrained to the declared maximum and the lower bound is nonzero.",
    )
    require(
        "KF03-SRC-003",
        "fn renew_claim(" in jobs
        and "JobStore::renew_claim must be implemented with claim fencing and store time" in jobs,
        "platform renewal port defaults fail closed",
        "New JobStore adapters cannot inherit a permissive renewal implementation.",
    )
    require(
        "KF03-SRC-004",
        "fn renew_claim_for(" in jobs
        and "TenantJobStore::renew_claim_for must be implemented with tenant and claim fencing" in jobs,
        "tenant renewal port defaults fail closed",
        "Tenant renewals require tenant scope and claim fencing.",
    )
    require(
        "KF03-SRC-005",
        "fn renew_claim(" in function_body(jobs, "impl JobStore for InMemoryJobStore", "impl TenantJobStore for InMemoryJobStore")
        and "fn renew_claim_for(" in function_body(jobs, "impl TenantJobStore for InMemoryJobStore", "impl JobStoreAdmin for InMemoryJobStore")
        and "current_claim_index" in jobs,
        "in-memory platform and tenant renewal",
        "The degraded/test store implements both fenced renewal surfaces.",
    )

    pg_platform = function_body(pg, "    fn renew_claim(\n", "    fn complete_claim(")
    pg_tenant = function_body(pg, "    fn renew_claim_for(\n", "    fn complete_claim_for(")
    pg_lease_ops = "clock_timestamp()" in pg and "lease_expires_at > clock_timestamp()" in pg
    require(
        "KF03-SRC-006",
        "lease_expires_at" in pg_platform
        and "claim_generation" in pg_platform
        and "claimed_by" in pg_platform
        and "deadline > clock_timestamp()" in pg_platform
        and "clock_timestamp()" in pg_platform
        and pg_lease_ops,
        "PostgreSQL platform renewal uses database time and full fence",
        "PostgreSQL renewal validates running state, generation, owner, live lease and hard deadline with clock_timestamp().",
    )
    require(
        "KF03-SRC-007",
        "lease_expires_at" in pg_tenant
        and "tenant_id = $2" in pg_tenant
        and "claim_generation" in pg_tenant
        and "claimed_by" in pg_tenant
        and "scoped_miss" in pg_tenant
        and "clock_timestamp()" in pg_tenant,
        "PostgreSQL tenant renewal is scoped",
        "Tenant renewal predicates on tenant, generation and owner and preserves the scoped not-found projection.",
    )

    mysql_platform = function_body(mysql, "    fn renew_claim(\n", "    fn complete_claim(")
    mysql_tenant = function_body(mysql, "    fn renew_claim_for(\n", "    fn complete_claim_for(")
    require(
        "KF03-SRC-008",
        "lease_expires_at" in mysql_platform
        and "claim_generation" in mysql_platform
        and "claimed_by" in mysql_platform
        and "lease_expires_at > UTC_TIMESTAMP(6)" in mysql_platform
        and "deadline > UTC_TIMESTAMP(6)" in mysql_platform
        and "SELECT id FROM jobs_queue" in mysql_platform
        and "FOR UPDATE" in mysql_platform
        and ".fetch_optional(&mut *tx)" in mysql_platform
        and "let Some(renewed) = renewed else" in mysql_platform,
        "MySQL platform renewal uses database time and full fence",
        "MySQL renewal validates state, generation, owner, current expiry and hard deadline using UTC_TIMESTAMP(6).",
    )
    require(
        "KF03-SRC-009",
        "lease_expires_at" in mysql_tenant
        and "tenant_id = ?" in mysql_tenant
        and "claim_generation" in mysql_tenant
        and "claimed_by" in mysql_tenant
        and "scoped_miss" in mysql_tenant
        and "UTC_TIMESTAMP(6)" in mysql_tenant
        and "SELECT id FROM jobs_queue" in mysql_tenant
        and "FOR UPDATE" in mysql_tenant
        and ".fetch_optional(&mut *tx)" in mysql_tenant
        and "let Some(renewed) = renewed else" in mysql_tenant,
        "MySQL tenant renewal is scoped",
        "Tenant renewal predicates on tenant, generation and owner and keeps the tenant-missing projection.",
    )

    require(
        "KF03-SRC-010",
        bool(pg_migration)
        and pg_migration == pg_up
        and "lease_expires_at timestamptz" in pg_migration
        and "ck_jobs_queue_lease_state" in pg_migration
        and "ix_jobs_queue_running_lease_expiry" in pg_migration
        and bool(pg_down)
        and "DROP COLUMN IF EXISTS lease_expires_at" in pg_down,
        "PostgreSQL forward and rollback migration pair",
        "Canonical PostgreSQL migration matches the reversible pair and includes state invariant and expiry index.",
    )
    require(
        "KF03-SRC-011",
        "lease_expires_at DATETIME(6)" in mysql_migration
        and "ck_jobs_queue_lease_state" in mysql_migration
        and "ix_jobs_queue_running_lease_expiry" in mysql_migration
        and "DATE_ADD(claimed_at, INTERVAL 900 SECOND)" in mysql_migration,
        "MySQL lease schema migration",
        "MySQL migration persists microsecond expiry, backfills the prior 900-second lease and adds state/index constraints.",
    )
    require(
        "KF03-SRC-012",
        "lease_expires_at = LEAST(" in pg
        and "lease_expires_at = LEAST(" in mysql
        and "lease_expires_at = NULL" in pg
        and "lease_expires_at = NULL" in mysql,
        "claim/reclaim and invalidation paths",
        "Both durable adapters set lease expiry on claim and clear it on relevant state transitions.",
    )
    require(
        "KF03-SRC-013",
        "job_execution_binding(&job)" in broker
        and "immutable_claim.lease_expires_at = None" in engine
        and "let effective_deadline = job.deadline.min(profile_deadline)" in engine
        and "impl ExecutionFence for LeaseExecutionFence" in broker,
        "immutable claim binding and separately renewed lease authority",
        "The signed binding excludes only renewable lease expiry; claim identity is signed while lease liveness is checked against the durable store.",
    )

    heartbeat_policy = broker
    heartbeat_cargo = read(root, "platform/eghil-jobs/Cargo.toml")
    require(
        "KF03-SRC-014",
        "pub struct HeartbeatPolicy" in heartbeat_policy
        and "pub lease_secs: u64" in heartbeat_policy
        and "pub interval_secs: u64" in heartbeat_policy
        and "pub max_jitter_secs: u64" in heartbeat_policy
        and "pub safety_margin_secs: u64" in heartbeat_policy
        and "pub fn validate(&self)" in heartbeat_policy
        and "pub fn validate_attestation_ttl" in heartbeat_policy,
        "bounded heartbeat and attestation policy",
        "Heartbeat lease, interval, jitter, safety margin and signer TTL are validated before execution.",
    )
    require(
        "KF03-SRC-015",
        "pub async fn execute_with_heartbeat" in heartbeat_policy
        and "self.execute_with_heartbeat(runner, handler, HeartbeatPolicy::default())" in heartbeat_policy
        and "heartbeat_loop(heartbeat_fence, heartbeat_verified, stop_rx)" in heartbeat_policy
        and "run_claimed_verified" in heartbeat_policy
        and "execute_verified_context_with_fence" in engine,
        "brokered execution heartbeat entry point",
        "Heartbeat orchestration and engine dispatch share the broker-issued claim authority.",
    )
    require(
        "KF03-SRC-016",
        "store.renew_claim(id, generation, &owner, lease_secs)" in heartbeat_policy
        and "spawn_blocking" in heartbeat_policy
        and "expiry <= safe_until" in heartbeat_policy
        and "serde_json::to_vec(&expected_compare)" in heartbeat_policy
        and "self.engine.refresh_verified_context(current, signed, &binding).await" in heartbeat_policy,
        "fenced async renewal and attestation refresh",
        "Renewal checks the immutable claim snapshot, renews by ID/generation/owner and refreshes the signed context only for the same claim binding.",
    )
    require(
        "KF03-SRC-017",
        "tokio::select!" in heartbeat_policy
        and "stop_tx.send(true)" in heartbeat_policy
        and "heartbeat.await" in heartbeat_policy
        and "tokio = { workspace = true }" in heartbeat_cargo,
        "structured heartbeat shutdown",
        "Handler completion signals and joins heartbeat; heartbeat failure cancels the execution path and cannot return success.",
    )

    context_attestation = read(root, "platform/eghil-context/src/attestation.rs")
    engine_core = read(root, "platform/eghil-engine/src/engine.rs")
    unit_core = read(root, "platform/eghil-engine/src/unit.rs")
    pg_tx = read(root, "crates/adapters/src/database/postgres/tx.rs")
    mysql_tx = read(root, "crates/adapters/src/database/mysql/tx.rs")
    memory_tx = read(root, "platform/eghil-engine/src/memory.rs")
    parity_tests = read(root, "platform/eghil-jobs/tests/engine_parity.rs")
    require(
        "KF03-SRC-018",
        "pub fn refresh_from(&self, refreshed: &VerifiedExecutionContext)" in context_attestation
        and "self.context.extend_verified_host_expiry(next)" in context_attestation
        and "self.application_binding_sha256 != refreshed.application_binding_sha256" in context_attestation
        and "current.refresh_from(&refreshed)" in engine_core
        and "current.matches_application_binding(expected_application_binding)" in engine_core
        and "verifier.verify_now(signed).await?" in engine_core,
        "attestation refresh preserves immutable verified context",
        "Refresh uses the pinned verifier, exact application binding and exact snapshot; only the shared short-lived attestation expiry is extended.",
    )
    require(
        "KF03-SRC-019",
        "pub async fn ensure_active" in unit_core
        and "fence.ensure_live(verified).await?" in unit_core
        and "permit.ensure_active().await?" in pg_tx
        and "permit.ensure_active().await?" in mysql_tx
        and "permit.ensure_active().await?" in memory_tx,
        "engine permit checks live authority at backend/commit boundaries",
        "The permit retains a verified context and live fence; all three backends recheck authority before staged state becomes visible.",
    )
    require(
        "KF03-SRC-020",
        "heartbeat_reissues_attestation_before_the_previous_ttl_expires" in parity_tests
        and "stale_generation_is_rejected_at_transaction_commit_boundary" in parity_tests
        and "BlockingHandler" in parity_tests,
        "attestation refresh and stale-generation tests authored",
        "Rust async regressions are authored for refresh past the previous TTL and rejection of a reclaimed generation at backend commit.",
    )
    require(
        "KF03-SRC-021",
        "pub enum JobLeaseEvent" in broker
        and "pub struct JobLeaseObservation" in broker
        and "pub trait JobLeaseObserver" in broker
        and "pub fn with_observer" in broker,
        "low-cardinality lease telemetry port",
        "Typed lifecycle observations omit job, tenant, worker, payload and credential identifiers.",
    )

    warning(
        "KF03-GAP-001",
        "production worker bootstrap",
        "The example host remains fail-closed: no production WorkerAuthenticator, signing-key provisioning/rotation, shared context replay-store bootstrap or tenant-scoped claim broker is wired.",
    )
    warning(
        "KF03-GAP-002",
        "revocation-to-commit atomicity",
        "The live claim is rechecked immediately before backend commit, but the lease-store operation uses a separate connection. A privileged revoke/defer racing after the last check and before COMMIT is not atomically excluded; production acceptance requires same-transaction row fencing or a formally constrained revocation model.",
    )
    warning(
        "KF03-GAP-003",
        "external side-effect fencing",
        "The Engine fence protects Engine-owned transactional writes only. Handler email, HTTP, payment and other effects require a transactional outbox and receiver-side idempotency/fencing.",
    )
    warning(
        "KF03-GAP-004",
        "control-plane connection capacity",
        "The pre-commit fence performs a job-store operation while the business transaction is open. Production needs a reserved control-plane pool, bounded pool acquisition and statement/lock timeouts.",
    )
    warning(
        "KF03-GAP-005",
        "observer implementation and alert wiring",
        "The broker defaults to NoopJobLeaseObserver. A production metrics/tracing adapter, dashboards and alerts are not configured.",
    )
    warning(
        "KF03-GAP-006",
        "job hard-deadline versus execution-profile deadline",
        "JobDef defaults to a 300-second timeout while JobEngineRunner caps the signed context deadline to the System profile's 60-second budget. Re-attestation cannot extend beyond that immutable context deadline; long-running jobs need a dedicated bounded job profile or step/checkpoint model.",
    )
    warning(
        "KF03-GAP-007",
        "production signer and verifier TTL alignment",
        "The default policy requires issuer TTL strictly greater than interval + maximum jitter + safety margin (30 seconds). The example trust root now sets 60 seconds but contains a nonfunctional placeholder key; production signer and verifier TTLs must be aligned and tested.",
    )
    warning(
        "KF03-VAL-001",
        "Rust toolchain validation",
        "Rust compilation, Cargo tests, Clippy, rustfmt and supported wasm-target compilation remain unverified in this environment.",
    )
    warning(
        "KF03-VAL-002",
        "database integration and linearizability validation",
        "PostgreSQL/MySQL migrations, renewal-vs-reclaim races, commit/revocation races, pool starvation and failover have not been run against live database servers.",
    )
    warning(
        "KF03-OPS-001",
        "database-version and rollback qualification",
        "Pin and verify the minimum MySQL version for enforced CHECK constraints; PostgreSQL rollback requires workers drained and discards independently renewed expiry state.",
    )

    blockers = [item for item in findings if item.severity == "BLOCKER"]
    warnings = [item for item in findings if item.severity == "WARNING"]
    return {
        "schema_version": SCHEMA_VERSION,
        "phase": "KF-03",
        "increment": "CONT-03",
        "title": "Durable Job Lease Renewal and Heartbeat — Lease-Aware Execution Authority",
        "status": "BLOCKED" if blockers else "IN_PROGRESS",
        "generated_at_utc": datetime.now(timezone.utc).isoformat(),
        "repository_root": str(root),
        "source_fingerprint_sha256": fingerprint(root),
        "summary": {
            "checks": len(findings),
            "passed": sum(item.severity == "PASS" for item in findings),
            "blockers": len(blockers),
            "warnings": len(warnings),
        },
        "findings": [asdict(item) for item in findings],
        "toolchain": {name: shutil.which(name) for name in ("cargo", "rustc", "rustfmt")},
        "claims": {
            "source_contracts_present": not blockers,
            "rust_compiled": False,
            "cargo_tests_run": False,
            "postgres_integration_run": False,
            "mysql_integration_run": False,
            "worker_heartbeat_implemented": True,
            "heartbeat_lifecycle_tests_implemented": True,
            "lease_aware_execution_authority_refresh_implemented": True,
            "backend_commit_fence_present": True,
            "postgres_in_transaction_revocation_lock_proven": False,
            "mysql_in_transaction_revocation_lock_proven": False,
            "external_effect_fencing_complete": False,
            "production_observer_wired": False,
            "kf03_accepted": False,
        },
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--report", type=Path, default=Path("target/kf03/cont03-contract-report.json"))
    args = parser.parse_args()
    try:
        report = audit(args.root)
        output = args.report if args.report.is_absolute() else args.root / args.report
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(report["summary"], sort_keys=True))
        print(f"KF-03 {report['status']}: {output}")
        return 1 if report["status"] == "BLOCKED" else 0
    except Exception as exc:  # source audit must remain diagnosable
        print(f"KF-03 audit failed: {type(exc).__name__}: {exc}")
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
