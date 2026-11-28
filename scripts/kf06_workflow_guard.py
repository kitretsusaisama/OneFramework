#!/usr/bin/env python3
"""Source conformance guard for KF06 CONT-01; not Rust/runtime proof."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any


def read(root: Path, relative: str) -> str:
    path = root / relative
    if not path.is_file():
        return ""
    return path.read_text(encoding="utf-8")


def run_checks(root: Path) -> dict[str, Any]:
    engine = read(root, "crates/platform-services/src/workflows/engine.rs")
    tests = read(root, "crates/platform-services/tests/durable_workflow_saga_tests.rs")
    rfc = read(root, "docs/engineering/KF06_DURABLE_WORKFLOW_RUNTIME.md")
    audit = read(root, "docs/engineering/KF06_CONT01_BASELINE_AUDIT.md")
    impl = read(root, "docs/engineering/KF06_CONT01_IMPLEMENTATION.md")
    runbook = read(root, "docs/runbooks/KF06_WORKFLOW_OPERATIONS.md")
    backlog = read(root, "BACKLOG.md")
    contract_path = root / "conformance/kf06/acceptance-contract.json"
    contract: dict[str, Any] = {}
    try:
        contract = json.loads(contract_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        pass

    checks = {
        "engine_explicitly_declares_process_local_not_durable": "survive process restart" in engine and "NOT durable or cluster-safe" in engine,
        "instance_execution_token_is_not_serialized": "#[serde(skip)]\n    execution_token: Option<Uuid>" in engine,
        "same_instance_concurrent_execution_rejected": "instance.execution_token.is_some()" in engine and "WorkflowError::AlreadyExecuting(instance_id)" in engine,
        "exact_execution_token_checked_on_drop": "instance.execution_token != Some(self.token)" in engine,
        "interrupted_running_or_compensating_work_quarantined": "WorkflowState::Running | WorkflowState::Compensating" in engine and "WorkflowState::Quarantined" in engine and "ambiguous in-flight side effect" in engine,
        "workflow_definition_name_bound_to_instance": "DefinitionNameMismatch" in engine and "instance.workflow_name != definition.name" in engine,
        "empty_and_oversized_definition_rejected": "self.steps.is_empty() || self.steps.len() > 1024" in engine and "self.name.len() > 128" in engine,
        "step_names_bounded_and_non_empty": "step.name.trim().is_empty() || step.name.len() > 128" in engine,
        "duplicate_step_names_rejected": "duplicate step name" in engine and "names.insert(step.name.as_str())" in engine,
        "checkpoint_sequence_must_be_contiguous": "checkpoint.step_index != expected_index" in engine,
        "checkpoint_step_name_must_match": "step.name != checkpoint.step_name" in engine,
        "latest_checkpoint_must_match_current_output": "last_checkpoint.output != instance.current_output" in engine,
        "approval_gate_blocks_run": "WorkflowState::WaitingForApproval" in engine and "WorkflowError::ApprovalRequired(instance_id)" in engine,
        "approval_principal_has_input_bounds": "approver.trim().is_empty() || approver.len() > 256" in engine,
        "waiting_state_requires_due_time": "WorkflowState::Waiting" in engine and "WorkflowError::NotReady(instance_id)" in engine,
        "terminal_workflow_replay_rejected": "state if state.is_terminal()" in engine and "WorkflowError::NotRunnable" in engine,
        "external_state_transition_blocked_during_execution": "instance.execution_token.is_some()" in engine and "pub fn transition_state" in engine,
        "checkpoint_is_documented_as_process_local": "process-local checkpoint" in engine and "not provide process-restart durability" in engine,
        "test_covers_same_instance_concurrent_runner": "test_concurrent_runner_is_rejected_for_same_instance" in tests,
        "test_covers_cancellation_quarantine": "test_cancelled_step_quarantines_ambiguous_execution" in tests,
        "test_covers_definition_identity": "test_workflow_name_mismatch_is_rejected_before_execution" in tests,
        "test_covers_invalid_step_names": "test_workflow_definition_rejects_duplicate_or_empty_step_names" in tests,
        "test_covers_approval_gate": "test_waiting_for_approval_cannot_be_run_without_approval" in tests,
        "test_covers_terminal_replay": "test_workflow_checkpoints_successful_steps_and_rejects_terminal_replay" in tests,
        "rfc_defines_indeterminate_side_effect_policy": "Ambiguous result" in rfc and "Indeterminate" in rfc,
        "rfc_defines_durable_compensation_ledger": "workflow_compensations" in rfc and "Durable compensation" in rfc,
        "rfc_defines_definition_version_pinning": "definition_version" in rfc and "definition_digest" in rfc,
        "rfc_requires_reuse_of_kf03_kf04_kf05": "reuse the job lease, outbox/inbox, transaction and fencing work" in rfc,
        "audit_documents_process_local_finding": "process-local `RwLock<HashMap" in audit,
        "implementation_records_open_runtime_limitations": "Native Rust build/test execution was not possible" in impl,
        "runbook_prohibits_production_use_of_reference_engine": "Do not run critical workflows on this engine in production" in runbook,
        "backlog_records_kf06_increment_plan": "## KF-06 — Durable Workflow Runtime and Saga Orchestration" in backlog and "### CONT-06 — Security, resilience, performance and operations" in backlog,
        "acceptance_contract_contains_final_gates": bool(contract.get("mandatory_final_gates")) and contract.get("status") == "IN_PROGRESS_SOURCE_CANDIDATE_NOT_ACCEPTED",
    }
    passed = sum(1 for ok in checks.values() if ok)
    return {
        "contract_id": "KF06-CONT-01-SOURCE-CONFORMANCE-v1",
        "phase": "KF-06",
        "increment": "CONT-01",
        "status": "SOURCE_PASS_RUNTIME_NOT_RUN" if passed == len(checks) else "SOURCE_GAPS",
        "checks_passed": passed,
        "checks_total": len(checks),
        "checks": checks,
        "runtime_status": "NOT_RUN",
        "blockers": [
            "cargo, rustc and rustfmt are unavailable in this environment",
            "no live PostgreSQL or MySQL service is available",
            "workflow instances remain in process-local memory; durable repository and SQL adapters are CONT-02/03",
            "external side-effect intent/checkpoint atomicity and durable compensation remain CONT-02/04/05",
        ],
        "limitations": [
            "This guard validates source structure and authored test presence only.",
            "It does not compile or execute Rust/Tokio code.",
            "A process-local execution token is not a cross-process lease or fencing authority.",
            "KF06 is not runtime-qualified or production accepted.",
        ],
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    root = args.root.resolve()
    report = run_checks(root)
    rendered = json.dumps(report, indent=2, sort_keys=True) + "\n"
    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(rendered, encoding="utf-8")
    print(rendered, end="")
    return 0 if report["checks_passed"] == report["checks_total"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
