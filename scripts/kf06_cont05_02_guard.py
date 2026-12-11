#!/usr/bin/env python3
"""KF06 CONT-05-02 source checks; not Rust or live database qualification."""
from __future__ import annotations
import argparse
import json
from pathlib import Path
from typing import Any


def read(root: Path, rel: str) -> str:
    path = root / rel
    return path.read_text(encoding="utf-8") if path.is_file() else ""


def run_checks(root: Path) -> dict[str, Any]:
    runner = read(root, "crates/platform-services/src/workflows/compensation_runner.rs")
    module = read(root, "crates/platform-services/src/workflows/mod.rs")
    facade = read(root, "crates/platform-services/src/lib.rs")
    pg = read(root, "crates/adapters/src/database/postgres/workflow_storage.rs")
    mysql = read(root, "crates/adapters/src/database/mysql/workflow_storage.rs")
    backlog = read(root, "BACKLOG.md")
    architecture = read(root, "docs/engineering/KF06_CONT05_02_COMPENSATION_RUNNER.md")
    qualification = read(root, "docs/engineering/KF06_CONT05_02_QUALIFICATION.md")
    runbook = read(root, "docs/runbooks/KF06_SAGA_COMPENSATION_RUNNER.md")
    checks = {
        "runner_module_exists_and_is_exported": all(x in module and x in facade for x in ["WorkflowCompensationRunner", "WorkflowCompensationContext", "InMemoryWorkflowCompensationRegistry"]),
        "immutable_registry_is_keyed_by_exact_definition_and_steps": all(x in runner for x in ["definition: DefinitionReference", "source_step_id", "compensation_step_id", "AlreadyRegistered"]),
        "handler_key_matches_pinned_manifest": "if &binding.handler_key != expected_handler_key" in runner and "compensation_handler_key" in runner,
        "manifest_is_reloaded_and_digest_validated": "manifest.validate()" in runner and "manifest.reference(instance.scope.clone())" in runner,
        "runner_requires_compensating_state": "instance.state != WorkflowState::Compensating" in runner,
        "runner_uses_durable_database_lease_port": "Arc<dyn DurableWorkflowExecutionLeaseStore>" in runner and "self.leases.acquire" in runner,
        "bounded_concurrency_is_enforced": "Semaphore::new(config.max_in_flight)" in runner and "try_acquire_owned" in runner,
        "bounded_drain_is_available": "close_for_drain" in runner and "wait_for_drain" in runner,
        "reverse_order_remains_database_authoritative": "list_pending(&scope, instance_id, 1)" in runner and "mark_running(start_command)" in runner,
        "intent_is_running_before_handler_invocation": runner.index("mark_running(start_command)") < runner.index("tokio::spawn(handler(context"),
        "lease_heartbeat_renews_current_lease": "leases.renew(lease, ttl_ms)" in runner and "lease_lost_tx.send(true)" in runner,
        "heartbeat_renewal_is_deadline_bounded": "tokio::time::timeout(" in runner and "Duration::from_millis(cadence_ms)" in runner,
        "lease_loss_aborts_handler_without_stale_commit": "handler_abort.abort()" in runner and "WorkflowCompensationError::LeaseLost" in runner,
        "handler_deadline_is_enforced": "tokio::time::timeout(Duration::from_millis(source_step.timeout_ms)" in runner,
        "panic_and_timeout_are_indeterminate": all(x in runner for x in ["workflow.compensation_timeout", "workflow.compensation_panic", "WorkflowCompensationOutcome::Indeterminate"]),
        "owned_tasks_abort_when_runner_future_is_dropped": "struct AbortOnDrop" in runner and "self.0.abort()" in runner,
        "stable_provider_idempotency_key_is_exposed": "provider_idempotency_key" in runner and "self.effect_id.0.to_string()" in runner,
        "request_digest_is_passed_to_compensation_context": "request_digest: record.intent.request_digest.clone()" in runner,
        "retry_is_only_for_proven_non_acceptance": "WorkflowCompensationOutcome::RetryableFailure" in runner and "OutcomeCertainty::NotAccepted" in runner,
        "retry_policy_is_pinned_to_source_manifest_step": "source_step.retry_policy" in runner,
        "retry_delay_is_deterministic_bounded": "compensation_retry_delay_ms" in runner and "MAX_RETRY_DELAY_MS" in runner and "sha2::Sha256::digest" in runner,
        "outcome_event_and_wakeup_are_committed_through_store": "self.compensations.commit_outcome(CompensationOutcomeCommit" in runner and "wakeup," in runner,
        "indeterminate_and_permanent_have_no_wakeup": "StepAttemptState::PermanentFailure" in runner and "StepAttemptState::Indeterminate" in runner and "Some(\"compensation.retry\")" in runner,
        "reconciliation_is_separate_from_pending": "list_reconciliation" in runner and "ReconciliationRequired" in runner,
        "workflow_lease_resource_check_pg_is_transaction_bound": "verify_compensation_workflow_fence_in_transaction" in pg and "FOR SHARE" in pg and "lease_expires_at > clock_timestamp()" in pg,
        "workflow_lease_resource_check_mysql_is_transaction_bound": "verify_compensation_workflow_fence_in_transaction" in mysql and "FOR SHARE" in mysql and "lease_expires_at > UTC_TIMESTAMP(6)" in mysql,
        "shared_resources_require_kf05_resource_token": all(x in architecture and x in runbook for x in ["resource-specific", "same transaction"]),
        "resource_fence_scope_is_not_conflated_with_instance_fence": "per-instance workflow generations are not a" in pg and "per-instance generations are not globally" in mysql and "comparable across workflows" in mysql,
        "rust_tests_cover_retry_and_registry_immutability": "retry_delay_is_deterministic_and_bounded" in runner and "compensation_registry_rejects_mutable_duplicate_binding" in runner,
        "runtime_blockers_are_explicit": all(x in qualification for x in ["NOT_RUN_TOOLCHAIN_UNAVAILABLE", "NOT_RUN_ENDPOINT_UNAVAILABLE", "NOT_INTEGRATED"]),
        "backlog_marks_source_and_runtime_work_separately": "CONT-05-02" in backlog and "application-specific shared-resource fencing" in backlog.lower() and "production acceptance remain open" in backlog,
    }
    passed = sum(checks.values())
    return {
        "phase": "KF06",
        "increment": "CONT-05-02",
        "status": "SOURCE_CONFORMANCE_ONLY",
        "checks": {"passed": passed, "failed": len(checks) - passed, "total": len(checks), "results": checks},
        "runtime_gates": {
            "rust_build": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
            "rustfmt_clippy_unit_tests": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
            "postgres_resource_fence_integration": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "mysql_resource_fence_integration": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "provider_idempotency_lost_response": "NOT_RUN",
            "multi_process_lease_turnover": "NOT_RUN",
            "application_resource_adapter_instrumentation": "APPLICATION_ADAPTER_INTEGRATION_REQUIRED",
            "eghil_host_worker_composition": "NOT_INTEGRATED",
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
