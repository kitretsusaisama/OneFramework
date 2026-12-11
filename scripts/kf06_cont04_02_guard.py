#!/usr/bin/env python3
"""KF06 CONT-04-02 source checks; never substitute for Rust/live DB acceptance."""
from __future__ import annotations
import argparse
import json
from pathlib import Path
from typing import Any


def read(root: Path, rel: str) -> str:
    path = root / rel
    return path.read_text(encoding="utf-8") if path.is_file() else ""


def run_checks(root: Path) -> dict[str, Any]:
    payload = read(root, "crates/platform-services/src/workflows/job_bridge.rs")
    worker = read(root, "crates/adapters/src/workflow_job_bridge.rs")
    workflows_mod = read(root, "crates/platform-services/src/workflows/mod.rs")
    adapters_mod = read(root, "crates/adapters/src/lib.rs")
    jobs = read(root, "platform/eghil-jobs/src/lib.rs")
    pg = read(root, "crates/adapters/src/database/postgres/jobstore.rs")
    my = read(root, "crates/adapters/src/database/mysql/jobstore.rs")
    backlog = read(root, "BACKLOG.md")
    worker_runbook = read(root, "docs/runbooks/KF06_WORKFLOW_JOB_WORKER.md")
    handoff = read(root, "crates/adapters/src/workflow_job_bridge/wakeup_handoff.rs")
    host = read(root, "examples/eghil-host-worker/src/main.rs")
    migration_manifest = read(root, "database/migrations-pairs/manifest.toml")
    pg_migration = read(root, "database/migrations/20261121000007_kf06_workflow_job_queue_indexes.sql")
    pg_pair_up = read(root, "database/migrations-pairs/20261121000007_kf06_workflow_job_queue_indexes.up.sql")
    mysql_migration = read(root, "database/migrations-mysql/20261121000007_kf06_workflow_job_queue_indexes.sql")
    mysql_pair_up = read(root, "database/migrations-pairs/20261121000007_kf06_workflow_job_queue_indexes.mysql.up.sql")
    migration_files = [
        "database/migrations-pairs/20261121000007_kf06_workflow_job_queue_indexes.up.sql",
        "database/migrations-pairs/20261121000007_kf06_workflow_job_queue_indexes.down.sql",
        "database/migrations-pairs/20261121000007_kf06_workflow_job_queue_indexes.mysql.up.sql",
        "database/migrations-pairs/20261121000007_kf06_workflow_job_queue_indexes.mysql.down.sql",
    ]
    checks = {
        "canonical_wakeup_payload_is_exported": "pub mod job_bridge;" in workflows_mod and "WorkflowDispatchJobPayload" in workflows_mod,
        "payload_has_explicit_versioned_schema": '"eghil.workflow.dispatch-job.v1"' in payload,
        "payload_rejects_unknown_schema_fields": "#[serde(deny_unknown_fields)]" in payload,
        "payload_validates_scope_event_instance_and_delay": all(x in payload for x in ["self.wakeup.scope.validate()", "event_id.is_nil()", "instance_id.0.is_nil()", "MAX_RETRY_DELAY_MS"]),
        "job_identity_is_stable_and_scope_qualified": "Uuid::new_v5" in payload and "tenant:{}" in payload and "event_id" in payload,
        "job_identity_tests_cover_scope_and_validation": "durable_job_identity_is_stable_and_scope_qualified" in payload and "payload_rejects_nil_event_and_oversized_delay" in payload,
        "adapter_bridge_is_feature_gated": "pub mod workflow_job_bridge;" in adapters_mod and "cfg(any(feature = \"postgres\", feature = \"mysql\"))" in adapters_mod,
        "durable_job_uses_authoritative_due_time_and_tenant_scope": all(x in worker for x in ["pub fn durable_job_for_workflow_wakeup_at", "wakeup.not_before_delay_ms = 0", "available_at,", "tenant_id", "claim_generation: 0", "JobStatus::Pending"]),
        "enqueue_duplicate_is_content_checked": all(x in worker for x in ["store.enqueue(job.clone())", "store.get(id)?", "existing.payload == job.payload", "existing.schema_version == job.schema_version", "existing.max_attempts == job.max_attempts", "workflow wake-up job identity is already bound to different content"]),
        "in_memory_enqueue_enforces_primary_key": "jobs.iter().any(|existing| existing.id == id)" in jobs and "job id already exists" in jobs,
        "in_memory_duplicate_and_queue_sweep_regressions_exist": "duplicate_job_primary_key_is_rejected_by_in_memory_store" in jobs and "queue_scoped_claim_does_not_sweep_other_queues" in jobs,
        "workflow_worker_claims_only_the_workflow_queue": "claim_from_queue(&worker, WORKFLOW_DISPATCH_QUEUE)" in worker and 'pub const WORKFLOW_DISPATCH_QUEUE: &str = "workflow"' in payload,
        "queue_claim_port_fails_closed_by_default": "JobStore::claim_from_queue must be implemented with an atomic queue predicate" in jobs,
        "in_memory_claim_filters_queue_during_selection_and_sweeps": "queue_filter.is_none_or(|queue| job.queue == queue)" in jobs and "queue_filter.is_none_or(|queue| job.queue == queue);" in jobs,
        "postgres_claim_and_housekeeping_are_queue_scoped": all(x in pg for x in ["fn claim_from_queue", "WHERE queue = $1 AND status IN", "WHERE queue = $3 AND status = 'running'", "WHERE queue = $3 AND ("]),
        "mysql_claim_and_housekeeping_are_queue_scoped": all(x in my for x in ["fn claim_from_queue", "WHERE queue = ? AND status IN", "WHERE queue = ? AND status = 'running'", "WHERE queue = ? AND ("]),
        "queue_index_migration_is_registered_and_reversible": all(x in migration_manifest for x in ["20261121000007_kf06_workflow_job_queue_indexes", "20261121000007_kf06_workflow_job_queue_indexes.up.sql", "20261121000007_kf06_workflow_job_queue_indexes.down.sql", "20261121000007_kf06_workflow_job_queue_indexes.mysql.up.sql", "20261121000007_kf06_workflow_job_queue_indexes.mysql.down.sql"]) and all((root / item).is_file() for item in migration_files),
        "postgres_index_migration_matches_pair": bool(pg_migration) and pg_migration == pg_pair_up and "ix_jobs_queue_name_claimable" in pg_migration and "ix_jobs_queue_name_lease_expiry" in pg_migration and "ix_jobs_queue_name_deadline" in pg_migration,
        "mysql_index_migration_matches_pair": bool(mysql_migration) and mysql_migration == mysql_pair_up and "ix_jobs_queue_name_claimable" in mysql_migration and "ix_jobs_queue_name_lease_expiry" in mysql_migration and "ix_jobs_queue_name_deadline" in mysql_migration,
        "worker_and_dispatcher_share_exact_worker_identity": "dispatcher.worker_id() != &config.worker_id" in worker,
        "worker_heartbeat_uses_claim_generation_and_owner": all(x in worker for x in ["store.renew_claim(", "job_id,", "generation,", "&owner_for_call", "DEFAULT_CLAIM_LEASE_SECS"]),
        "claim_loss_cancels_dispatch_and_owned_tasks": "wait_for_claim_loss(lost_rx)" in worker and "workflow job claim was lost; dispatch was cancelled" in worker,
        "job_completion_and_retry_are_claim_fenced": all(x in worker for x in ["store.complete_claim(id, generation, &owner)", "store.fail_claim(id, generation, &owner, failure_code)"]),
        "invalid_job_payload_is_quarantined_with_fenced_kill": all(x in worker for x in ["self.kill_claim(&job, &owner, \"workflow_dispatch.invalid_payload\")", "store.kill_claim(id, generation, &owner, failure_code)"]),
        "inbox_handoff_and_repump_are_completed_by_cont_04_03": "CONT-04-03" in backlog and "pub struct PgWorkflowWakeupHandoff" in handoff and "pub struct MySqlWorkflowWakeupHandoff" in handoff and "repump_pending" in handoff,
        "host_lifecycle_is_composed_in_cont_04_03": "WorkflowWakeupListener" in host and "workflow_worker_handle" in host and "workflow.definition_registry" in host and "bounded shutdown" in worker_runbook,
        "backlog_records_job_bridge_and_runtime_gates": "CONT-04-02" in backlog and "Run Rust formatting, compile and Tokio tests" in backlog,
    }
    passed = sum(checks.values())
    return {
        "phase": "KF06",
        "increment": "CONT-04-02",
        "status": "SOURCE_CONFORMANCE_ONLY",
        "checks": {"passed": passed, "failed": len(checks) - passed, "total": len(checks), "results": checks},
        "runtime_gates": {
            "rust_build": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
            "rustfmt_clippy_tokio": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
            "postgresql_job_claim": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "mysql_job_claim": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "multi_worker_claim_renew_complete": "NOT_RUN",
            "kf04_inbox_handoff_and_wakeup_repump": "SOURCE_IMPLEMENTED_CONT_04_03_RUNTIME_NOT_RUN",
        },
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    report = run_checks(args.root)
    rendered = json.dumps(report, indent=2, sort_keys=True)
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(rendered + "\n", encoding="utf-8")
    print(rendered)
    return 0 if report["checks"]["failed"] == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
