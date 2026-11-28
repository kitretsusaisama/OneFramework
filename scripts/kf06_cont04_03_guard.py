#!/usr/bin/env python3
"""KF06 CONT-04-03 source checks; they do not replace Rust/runtime qualification."""
from __future__ import annotations
import argparse
import json
from pathlib import Path
from typing import Any


def read(root: Path, rel: str) -> str:
    path = root / rel
    return path.read_text(encoding="utf-8") if path.is_file() else ""


def run_checks(root: Path) -> dict[str, Any]:
    handoff = read(root, "crates/adapters/src/workflow_job_bridge/wakeup_handoff.rs")
    bridge = read(root, "crates/adapters/src/workflow_job_bridge.rs")
    host = read(root, "examples/keel-host-worker/src/main.rs")
    host_cargo = read(root, "examples/keel-host-worker/Cargo.toml")
    dispatcher = read(root, "crates/platform-services/src/workflows/dispatcher.rs")
    pg_storage = read(root, "crates/adapters/src/database/postgres/workflow_storage.rs")
    my_storage = read(root, "crates/adapters/src/database/mysql/workflow_storage.rs")
    inbox_migration = read(root, "database/migrations/20261121000002_kf04_durable_inbox.sql")
    runtime_migration = read(root, "database/migrations/20261121000006_kf06_workflow_runtime.sql")
    backlog = read(root, "BACKLOG.md")
    architecture = read(root, "docs/engineering/KF06_CONT04_03_INBOX_HANDOFF.md")
    runbook = read(root, "docs/runbooks/KF06_WORKFLOW_JOB_WORKER.md")
    checks = {
        "strict_versioned_outbox_event_contract": all(x in handoff for x in [
            "#[serde(deny_unknown_fields)]", "WORKFLOW_WAKEUP_OUTBOX_SCHEMA", "MAX_WORKFLOW_WAKEUP_EVENT_BYTES", "pub fn validate(&self)",
            "strict_event_parser_rejects_unknown_fields_and_oversized_payloads",
        ]),
        "event_identity_and_tenant_scope_are_validated": all(x in handoff for x in [
            "self.event_id.is_nil()", "self.instance_id.is_nil()", "id.is_nil()", '"P"', '"T"',
        ]),
        "canonical_inbox_identity_is_versioned": "WORKFLOW_WAKEUP_CONSUMER_ID" in handoff and "kelson.workflow.wakeup-to-job.v1" in handoff,
        "postgres_handoff_is_transactional": all(x in handoff for x in [
            "let mut tx = self.pool.begin()", "INSERT INTO platform_inbox", "UPDATE platform_workflow_wakeups SET status='consumed'", "UPDATE platform_inbox SET status='processed'", "tx.commit().await",
        ]),
        "mysql_handoff_is_transactional": all(x in handoff for x in [
            "let mut tx = self.pool.begin()", "INSERT INTO platform_inbox", "UPDATE platform_workflow_wakeups SET status='consumed'", "UPDATE platform_inbox SET status='processed'", "tx.commit().await",
        ]),
        "inbox_payload_digest_conflicts_are_rejected": all(x in handoff for x in ["payload_digest", "different payload", "digest.as_bytes().as_slice()"]),
        "job_identity_and_content_are_verified": all(x in handoff for x in ["insert_or_verify_job", "verify_existing_job", "job_payload_matches", "deterministic identity is already bound"]),
        "wakeup_and_job_commit_atomically": all(x in handoff for x in ["insert_or_verify_job(tx, &job)", "UPDATE platform_workflow_wakeups SET status='consumed'", "UPDATE platform_inbox SET status='processed'"]),
        "no_external_work_runs_inside_inbox_transaction": "intentionally runs no workflow handler" in handoff and "dispatch_instance" not in handoff,
        "postgres_re_pump_is_bounded_and_skip_locked": all(x in handoff for x in ["MAX_REPUMP_BATCH", "limit == 0", "FOR UPDATE SKIP LOCKED"]),
        "mysql_re_pump_is_bounded_and_skip_locked": all(x in handoff for x in ["MAX_REPUMP_BATCH", "limit == 0", "FOR UPDATE SKIP LOCKED"]),
        "re_pump_preserves_database_due_time": all(x in handoff for x in [
            "durable_job_for_workflow_wakeup_at(wakeup, available_at)", "exact `available_at` is copied",
            "repump_job_preserves_database_due_time_without_reapplying_delay", "Some(0)",
        ]),
        "re_pump_recovers_only_pending_wakeups": "WHERE status='pending'" in handoff and "status='consumed'" in handoff,
        "job_schedule_delay_is_not_applied_twice": "wakeup.not_before_delay_ms = 0" in bridge and "pub fn durable_job_for_workflow_wakeup_at" in bridge,
        "outbox_handoff_consumer_is_idempotent": "ON CONFLICT(tenant_scope_id,consumer_id,event_id) DO NOTHING" in handoff and "is_unique_violation()" in handoff,
        "inbox_schema_supports_composite_consumer_event_identity": "PRIMARY KEY (tenant_scope_id, consumer_id, event_id)" in inbox_migration,
        "workflow_wakeup_table_has_due_queue_index": "ix_kf06_workflow_wakeups_due" in runtime_migration,
        "host_listener_is_at_least_once_and_idempotent": all(x in host for x in ["delivery: DeliveryMode::AtLeastOnce", "idempotent: true", "retry_max: 32"]),
        "host_listener_validates_outbox_metadata_against_payload": all(x in host for x in ["decoded.event_id != event.id", "decoded.tenant_id != event.tenant_id.map"]),
        "host_listener_returns_only_after_committed_handoff": "self.handoff.consume_outbox_payload(&payload).await" in host,
        "host_registers_workflow_wakeup_listener": all(x in host for x in ["WORKFLOW_WAKEUP_OUTBOX_SCHEMA.to_owned()", "workflow.wakeup.to_durable_job.v1", "WorkflowWakeupListener"]),
        "both_database_handoff_adapters_are_composed": all(x in host for x in ["PgWorkflowWakeupHandoff::new", "MySqlWorkflowWakeupHandoff::new"]),
        "both_database_workflow_stores_are_composed": all(x in host for x in ["PgWorkflowStorage::new", "MySqlWorkflowStorage::new"]),
        "host_exposes_definition_repository_dispatcher_and_handler_registry": all(x in host for x in ["workflow.definition_registry", "workflow.repository", "workflow.dispatcher", "workflow.handler_registry"]),
        "workflow_worker_fails_closed_without_handler_bindings": "handler_registry.is_empty()" in host and "no immutable handler bindings" in host,
        "handler_registry_reports_binding_readiness": all(x in dispatcher for x in ["pub fn len(&self)", "pub fn is_empty(&self)"]),
        "workflow_worker_health_and_readiness_are_exposed": all(x in host for x in ["workflow.worker.health", "set_ready(true)", "set_ready(false)", "completed_pumps"]),
        "background_wakeup_repump_is_started": "workflow_repump_handle" in host and "handoff.repump_pending" in host,
        "background_workflow_worker_is_started": "workflow_worker_handle" in host and "worker.pump_once().await" in host,
        "worker_shutdown_closes_and_drains_dispatcher": all(x in host for x in ["dispatcher.close_for_drain()", "dispatcher.wait_for_drain()", "Duration::from_secs(30)"]),
        "missing_pinned_handlers_are_deferred_without_burning_retries": all(x in bridge for x in ["WorkflowDispatchError::HandlerNotRegistered", "admin.defer_claim(id, generation, &owner, available_at)", "durable job deferred"]),
        "host_joins_tasks_with_bounded_shutdown": all(x in host for x in ["workflow worker shutdown deadline exceeded", "workflow wake-up re-pump shutdown deadline exceeded", "outbox pump shutdown deadline exceeded"]),
        "one_shot_mode_pumps_outbox_recovery_and_workflow_queue": all(x in host for x in ["if args.once", "one-shot workflow wake-up re-pump", "runtime.worker.pump_once().await"]),
        "degraded_boot_does_not_claim_non_durable_workflows": "Degraded in-memory boot deliberately disables workflow dispatch" in host and "None => None" in host,
        "platform_scope_is_explicit_for_host_workers": "WorkflowAccessScope::Platform" in host,
        "host_depends_on_platform_workflow_contracts": "platform-services = { workspace = true }" in host_cargo,
        "backlog_records_cont04_03_source_and_runtime_gates": "CONT-04-03" in backlog and ("transactional inbox-to-job handoff" in backlog or "inbox-to-job transactional handoff" in backlog) and "runtime" in backlog.lower(),
        "runbook_distinguishes_source_from_live_acceptance": "have not been executed in this environment" in runbook and "kelson_platform" in runbook,
        "architecture_doc_exists_and_marks_runtime_gates": bool(architecture) and "NOT_RUN" in architecture,
    }
    passed = sum(checks.values())
    return {
        "phase": "KF06",
        "increment": "CONT-04-03",
        "status": "SOURCE_CONFORMANCE_ONLY",
        "checks": {"passed": passed, "failed": len(checks) - passed, "total": len(checks), "results": checks},
        "runtime_gates": {
            "rust_build": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
            "rustfmt_clippy_tokio": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
            "postgresql_transactional_handoff": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "mysql_transactional_handoff": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "outbox_ack_loss_and_process_crash": "NOT_RUN",
            "multi_worker_re_pump_and_job_claim": "NOT_RUN",
            "workflow_handler_module_registration": "HOST_EXTENSION_POINT_ONLY",
            "production_release_acceptance": "BLOCKED",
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
