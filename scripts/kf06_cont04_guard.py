#!/usr/bin/env python3
"""KF06 CONT-04 source conformance checks; not native/runtime proof."""
from __future__ import annotations
import argparse, json
from pathlib import Path
from typing import Any


def read(root: Path, rel: str) -> str:
    path = root / rel
    return path.read_text(encoding="utf-8") if path.is_file() else ""


def run_checks(root: Path) -> dict[str, Any]:
    dispatcher = read(root, "crates/platform-services/src/workflows/dispatcher.rs")
    contracts = read(root, "crates/platform-services/src/workflows/contracts.rs")
    workflows_mod = read(root, "crates/platform-services/src/workflows/mod.rs")
    services_lib = read(root, "crates/platform-services/src/lib.rs")
    pg = read(root, "crates/adapters/src/database/postgres/workflow_storage.rs")
    my = read(root, "crates/adapters/src/database/mysql/workflow_storage.rs")
    backlog = read(root, "BACKLOG.md")
    checks = {
        "dispatcher_module_is_exported": "pub mod dispatcher;" in workflows_mod and "WorkflowDispatcher" in workflows_mod,
        "dispatcher_uses_bounded_semaphore": "Semaphore::new(config.max_in_flight)" in dispatcher and "try_acquire_owned" in dispatcher,
        "dispatcher_rejects_work_while_draining": "close_for_drain" in dispatcher and "wait_for_drain" in dispatcher and "WorkflowDispatchError::Draining" in dispatcher,
        "dispatcher_rechecks_admission_after_permit_for_drain_race": "Close the admission race with `close_for_drain`" in dispatcher,
        "dispatcher_requires_durable_lease_marker": "Arc<dyn DurableWorkflowExecutionLeaseStore>" in dispatcher,
        "durable_lease_marker_declared_and_exported": "pub trait DurableWorkflowExecutionLeaseStore: WorkflowExecutionLeaseStore" in contracts and "DurableWorkflowExecutionLeaseStore" in services_lib,
        "postgres_declares_durable_lease_store": "impl DurableWorkflowExecutionLeaseStore for PgWorkflowStorage" in pg,
        "mysql_declares_durable_lease_store": "impl DurableWorkflowExecutionLeaseStore for MySqlWorkflowStorage" in my,
        "heartbeat_renews_database_lease": "leases.renew(lease, ttl_ms).await" in dispatcher and "lease_lost_tx.send(true)" in dispatcher,
        "step_timeout_is_hard_deadline": "tokio::time::timeout(Duration::from_millis(step.timeout_ms)" in dispatcher,
        "lease_loss_cancels_handler_wait": "wait_for_lease_loss(lease_lost_rx)" in dispatcher and "WorkflowDispatchError::LeaseLost" in dispatcher,
        "handler_registry_is_immutable_and_version_pinned": "HashMap<HandlerBindingKey, HandlerBinding>" in dispatcher and "AlreadyRegistered" in dispatcher,
        "handler_binding_uses_exact_definition_and_step": "definition: DefinitionReference" in dispatcher and "step_id: StepId" in dispatcher,
        "handler_key_is_checked_against_manifest": "HandlerKeyMismatch" in dispatcher and "&binding.handler_key != expected_handler_key" in dispatcher,
        "step_intent_precedes_handler_invocation": dispatcher.index("self.attempts.begin(intent).await?") < dispatcher.index("tokio::spawn(handler(context, input))"),
        "attempt_start_is_fenced_before_handler_invocation": dispatcher.index("self.attempts.mark_running") < dispatcher.index("tokio::spawn(handler(context, input))"),
        "handler_and_heartbeat_tasks_abort_on_dispatch_drop": "struct AbortOnDrop<T>" in dispatcher and "impl<T> Drop for AbortOnDrop<T>" in dispatcher,
        "abort_on_drop_has_async_regression_test": "async fn abort_on_drop_cancels_owned_handler_task()" in dispatcher,
        "handler_panic_and_cancellation_become_indeterminate": "join_error.is_panic()" in dispatcher and "workflow.handler_cancelled" in dispatcher,
        "loaded_manifest_is_revalidated_before_execution": "manifest.validate().map_err(|_| WorkflowDispatchError::DefinitionMismatch)?" in dispatcher,
        "attempt_start_contract_is_defined": "fn mark_running<'a>" in contracts,
        "postgres_attempt_start_checks_lease_and_active_instance": all(x in pg for x in ["fn mark_running", "verify_execution_lease", "platform_workflow_instances", "instance.state != WorkflowState::Running"]),
        "mysql_attempt_start_checks_lease_and_active_instance": all(x in my for x in ["fn mark_running", "verify_execution_lease", "platform_workflow_instances", "instance.state!=WorkflowState::Running"]),
        "attempt_start_and_event_are_atomic_postgres": "event_type: WorkflowEventType::parse(\"workflow.step.started\")" in pg and "Self::insert_event(&mut tx, cols, &event).await?" in pg,
        "attempt_start_and_event_are_atomic_mysql": "WorkflowEventType::parse(\"workflow.step.started\")" in my and "Self::insert_event(&mut tx,cols,&event).await?" in my,
        "consistent_lease_instance_attempt_lock_order": "Lock order is lease -> instance -> attempt" in pg and "Lock order is lease -> instance -> attempt" in my,
        "completion_requires_durable_running_state_postgres": "attempt.state != StepAttemptState::Running" in pg,
        "completion_requires_durable_running_state_mysql": "attempt.state!=StepAttemptState::Running" in my,
        "stable_effect_identity_is_run_scoped": "EffectId::derive(" in dispatcher and "EffectKind::Forward" in dispatcher,
        "attempt_ids_are_stable_per_attempt": "Uuid::new_v5(&effect_id.0, &attempt_number.to_be_bytes())" in dispatcher,
        "retry_backoff_is_deterministic_jittered_and_bounded": "retry_delay_ms" in dispatcher and "Sha256::digest(material)" in dispatcher and "MAX_RETRY_DELAY_MS" in dispatcher,
        "retry_wakeup_uses_database_relative_delay_contract": "not_before_delay_ms: delay_ms" in dispatcher and "not_before_delay_ms: u64" in contracts,
        "uncertain_or_orphaned_running_attempt_is_not_replayed": "StepAttemptState::Running =>" in dispatcher and "commit_indeterminate" in dispatcher and "StepAttemptState::Indeterminate" in dispatcher,
        "handler_timeout_maps_to_indeterminate": "step handler deadline elapsed; external acceptance is unknown" in dispatcher and "handler_abort.abort()" in dispatcher,
        "successful_step_commit_uses_atomic_repository_port": "commit_step_completion(commit).await" in dispatcher,
        "step_result_emits_wakeup_for_kf04_outbox": "Self::insert_wakeup" in pg and "platform_outbox" in pg and "Self::insert_wakeup" in my and "platform_outbox" in my,
        "dispatcher_does_not_create_second_broker_relay": "does not own a broker relay" in dispatcher and "RelayWorker" not in dispatcher and "BrokerTransport" not in dispatcher,
        "step_input_excludes_old_run_checkpoints": "checkpoint.run_generation == instance.run_generation" in dispatcher,
        "step_dependency_selection_is_enforced": "step.dependencies.iter().all(|dependency| completed.contains(dependency))" in dispatcher,
        "free_form_failure_reasons_are_not_persisted": "fn reason_digest" in dispatcher and "reason_sha256" in dispatcher and '"reason": bounded_reason' not in dispatcher,
        "typed_failure_class_required_for_failed_completion": "self.output.is_none() && self.failure_class.is_some()" in contracts,
        "mysql_scope_limitation_is_documented": "MySQL has no native RLS" in my,
        "backlog_records_cont04_scope_and_open_runtime_gates": "### CONT-04 — Dispatcher, worker lifecycle and KF03/KF04/KF05 integration" in backlog and "[ ] Run Rust formatting, compile and Tokio tests" in backlog,
    }
    passed = sum(checks.values())
    return {
        "phase": "KF06",
        "increment": "CONT-04-01",
        "status": "SOURCE_CONFORMANCE_ONLY",
        "checks": {"passed": passed, "failed": len(checks) - passed, "total": len(checks), "results": checks},
        "runtime_gates": {
            "rust_build": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
            "postgresql": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "mysql": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "kf03_job_claim_integration": "NOT_IMPLEMENTED_IN_THIS_INCREMENT",
            "kf04_inbox_consumer_handoff": "NOT_IMPLEMENTED_IN_THIS_INCREMENT",
            "multi_process_crash_and_lease_chaos": "NOT_RUN",
        },
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    result = run_checks(args.root)
    text = json.dumps(result, indent=2, sort_keys=True)
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(text + "\n", encoding="utf-8")
    print(text)
    return 0 if result["checks"]["failed"] == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
