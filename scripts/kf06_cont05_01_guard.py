#!/usr/bin/env python3
"""KF06 CONT-05-01 source checks. These do not replace native/database qualification."""
from __future__ import annotations
import argparse
import json
from pathlib import Path
from typing import Any


def read(root: Path, rel: str) -> str:
    path = root / rel
    return path.read_text(encoding="utf-8") if path.is_file() else ""


def run_checks(root: Path) -> dict[str, Any]:
    contracts = read(root, "crates/platform-services/src/workflows/contracts.rs")
    workflow_mod = read(root, "crates/platform-services/src/workflows/mod.rs")
    platform_lib = read(root, "crates/platform-services/src/lib.rs")
    pg = read(root, "crates/adapters/src/database/postgres/workflow_storage.rs")
    mysql = read(root, "crates/adapters/src/database/mysql/workflow_storage.rs")
    backlog = read(root, "BACKLOG.md")
    architecture = read(root, "docs/engineering/KF06_CONT05_01_SAGA_COMPENSATION_LIFECYCLE.md")
    runbook = read(root, "docs/runbooks/KF06_SAGA_COMPENSATION.md")
    pg_comp = pg[pg.find("impl CompensationStore for PgWorkflowStorage {"):pg.find("impl ApprovalStore for PgWorkflowStorage {")]
    my_comp = mysql[mysql.find("impl CompensationStore for MySqlWorkflowStorage {"):mysql.find("fn state_key(")]
    checks = {
        "start_commit_contract_is_exported": all(x in contracts and x in workflow_mod and x in platform_lib for x in ["CompensationStartCommit"]),
        "start_commit_binds_scope_instance_and_lease": all(x in contracts[contracts.find("impl CompensationStartCommit"):contracts.find("pub struct CompensationOutcomeCommit")] for x in ["self.lease.instance_id != self.instance_id", "self.lease.scope != self.scope", "self.event_id.is_nil()"]),
        "store_uses_fenced_mark_running": "fn mark_running<'a>" in contracts and "fn mark_running<'a>" in pg_comp and "fn mark_running<'a>" in my_comp,
        "unsafe_unleased_record_intent_port_removed": "fn record_intent<'a>" not in contracts and "fn record_intent<'a>" not in pg and "fn record_intent<'a>" not in mysql,
        "running_transition_increments_attempt_before_call": all("record.attempts.checked_add(1)" in x and "record.state = StepAttemptState::Running" in x for x in [pg_comp, my_comp]),
        "running_transition_emits_atomic_event": all("Self::insert_event(&mut tx, cols, &event).await?" in x and "tx.commit().await" in x for x in [pg_comp, my_comp]),
        "execution_lease_is_verified_before_instance_lock": all(x.index("Self::verify_execution_lease") < x.index("SELECT record_payload FROM platform_workflow_instances") for x in [pg_comp, my_comp]),
        "instance_state_and_run_generation_are_checked": all("instance.state != WorkflowState::Compensating" in x and "instance.run_generation != command.run_generation" in x for x in [pg_comp, my_comp]),
        "reverse_ordinal_dependencies_are_enforced": all("reverse_ordinal < $5" in pg_comp and "reverse_ordinal < ?" in my_comp for _ in [0]),
        "only_intent_or_retryable_failure_can_start": all("StepAttemptState::Intent | StepAttemptState::RetryableFailure" in x for x in [pg_comp, my_comp]),
        "duplicate_start_is_event_digest_bound": all("last_event_id == Some(command.event_id)" in x and "last_event_payload_digest.as_ref() == Some(&start_digest)" in x for x in [pg_comp, my_comp]),
        "outcome_requires_running_record": all("record.state != StepAttemptState::Running" in x for x in [pg_comp, my_comp]),
        "outcome_uses_same_lock_order_as_start": all(x.index("Self::verify_execution_lease") < x.index("SELECT record_payload FROM platform_workflow_instances") < x.index("SELECT record_payload FROM platform_workflow_compensations") for x in [pg_comp, my_comp]),
        "outcome_digest_binds_replay_payload": all("last_event_payload_digest.as_ref() == Some(&outcome_digest)" in x and "record.last_event_payload_digest = Some(outcome_digest)" in x for x in [pg_comp, my_comp]),
        "outcome_commit_does_not_increment_attempt_counter": all("record.attempts.saturating_add(1)" not in x for x in [pg_comp, my_comp]),
        "outcome_event_and_wakeup_are_atomic": all("Self::insert_event(&mut tx, cols, &event).await?" in x and "Self::insert_wakeup(&mut tx, cols, wakeup).await?" in x for x in [pg_comp, my_comp]),
        "pending_query_excludes_ambiguous_outcomes": all("c.state IN ('intent','retryable_failure')" in x for x in [pg_comp, my_comp]),
        "reconciliation_query_includes_running_and_indeterminate": all("c.state IN ('running','permanent_failure','indeterminate')" in x for x in [pg_comp, my_comp]),
        "pending_query_is_current_run_and_compensating_state_only": all("c.run_generation=i.run_generation" in x and "i.state='compensating'" in x for x in [pg_comp, my_comp]),
        "pending_and_reconciliation_results_are_bounded_and_ordered": all("validate_page_size(limit)" in x and "ORDER BY c.reverse_ordinal ASC LIMIT" in x for x in [pg_comp, my_comp]),
        "record_event_digest_is_backward_compatible": "#[serde(default)]\n    pub last_event_payload_digest" in contracts and "#[serde(default)]\n    pub last_event_id" in contracts,
        "plan_rejects_duplicate_source_steps": "source_step_ids" in contracts and "!source_step_ids.insert(item.source_step_id.clone())" in contracts,
        "retry_wakeup_only_allowed_for_retryable_failure": "self.outcome == StepAttemptState::RetryableFailure && self.wakeup.is_none()" in contracts and "StepAttemptState::Succeeded | StepAttemptState::RetryableFailure" in contracts,
        "approval_and_timer_ledgers_remain_in_cont03": "ApprovalStore" in contracts and "TimerStore" in contracts and "platform_workflow_approval_gates" in pg and "platform_workflow_timers" in mysql,
        "backlog_records_cont05_increment_and_remaining_gates": "CONT-05-01" in backlog and "native" in backlog.lower() and "CONT-06" in backlog,
        "architecture_document_distinguishes_source_and_runtime": bool(architecture) and "SOURCE_CONFORMANCE_ONLY" in architecture and "NOT_RUN" in architecture,
        "runbook_has_reconciliation_do_not_replay_policy": all(x in runbook.lower() for x in ["indeterminate", "do not", "replay"]),
    }
    passed = sum(checks.values())
    return {
        "phase": "KF06",
        "increment": "CONT-05-01",
        "status": "SOURCE_CONFORMANCE_ONLY",
        "checks": {"passed": passed, "failed": len(checks) - passed, "total": len(checks), "results": checks},
        "runtime_gates": {
            "rust_build": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
            "rustfmt_clippy_unit_tests": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
            "postgres_compensation_race_tests": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "mysql_compensation_race_tests": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "process_crash_after_external_acceptance": "NOT_RUN",
            "resource_side_fencing": "HANDLER_CONTRACT_REQUIRED_IN_CONT05_02",
            "approval_expiry_and_timer_sweeps": "PERSISTENCE_EXISTS_OPERATIONAL_POLICY_PENDING",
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
