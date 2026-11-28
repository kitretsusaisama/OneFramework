#!/usr/bin/env python3
"""KF06 CONT-05-03-01 source checks; not Rust or live database qualification."""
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
    service = read(root, "crates/platform-services/src/workflows/approval_ops.rs")
    module = read(root, "crates/platform-services/src/workflows/mod.rs")
    facade = read(root, "crates/platform-services/src/lib.rs")
    pg = read(root, "crates/adapters/src/database/postgres/workflow_storage.rs")
    mysql = read(root, "crates/adapters/src/database/mysql/workflow_storage.rs")
    backlog = read(root, "BACKLOG.md")
    design = read(root, "docs/engineering/KF06_CONT05_03_01_APPROVAL_OPERATIONS.md")
    qualification = read(root, "docs/engineering/KF06_CONT05_03_01_QUALIFICATION.md")
    runbook = read(root, "docs/runbooks/KF06_APPROVAL_OPERATIONS.md")
    manifest = read(root, "database/migrations-pairs/manifest.toml")
    pg_up = read(root, "database/migrations-pairs/20261121000008_kf06_approval_expiry_index.up.sql")
    pg_down = read(root, "database/migrations-pairs/20261121000008_kf06_approval_expiry_index.down.sql")
    my_up = read(root, "database/migrations-pairs/20261121000008_kf06_approval_expiry_index.mysql.up.sql")
    my_down = read(root, "database/migrations-pairs/20261121000008_kf06_approval_expiry_index.mysql.down.sql")
    checks = {
        "approval_service_module_is_exported": "pub mod approval_ops;" in module and "WorkflowApprovalService" in module and "WorkflowApprovalService" in facade,
        "approval_operations_store_extends_durable_decision_store": "pub trait ApprovalOperationsStore: ApprovalStore" in contracts,
        "gate_snapshot_contains_database_clock_and_pinned_policy": all(x in contracts for x in ["pub struct ApprovalGateSnapshot", "policy_version: PolicyVersion", "observed_at_epoch_ms", "expires_at_epoch_ms"]),
        "snapshot_validates_dual_control_minimum_and_distinctness": "self.dual_control && (self.required_approvals < 2 || !self.require_distinct_approvers)" in contracts,
        "snapshot_rejects_approved_votes_above_quorum": "self.approved_count > self.required_approvals" in contracts and "approval_snapshot_rejects_votes_above_the_persisted_quorum" in service,
        "request_does_not_accept_principal_or_scope_fields": "pub struct ApprovalDecisionRequest" in service and "pub principal_id:" not in service[service.find("pub struct ApprovalDecisionRequest"):service.find("pub enum WorkflowApprovalError")],
        "actor_identity_is_injected_from_verified_host_context": all(x in service for x in ["pub trait AuthenticatedWorkflowActor", "actor.workflow_scope()", "actor.principal_id()", "if principal_id.0.is_nil()"]),
        "policy_authorizer_is_required": "Arc<dyn WorkflowApprovalAuthorizer>" in service and "self.authorizer.authorize" in service,
        "persisted_policy_version_is_compared_before_decision": "grant.policy_version != gate.policy_version" in service and "grant.policy_version != latest.policy_version" in service,
        "idempotent_prior_decision_is_looked_up_and_exactly_matched": all(x in service for x in ["get_decision(", "return_prior(", "decision.idempotency_id != request.idempotency_id", "decision.principal != *principal_id"]),
        "idempotent_retry_reauthorizes_before_returning_workflow_data": all(x in service for x in ["An idempotent retry is still an authenticated read", "self.authorizer.authorize(ApprovalAuthorizationRequest", "decision.policy_version != gate.policy_version", "prior.expires_at_epoch_ms != Some(gate.expires_at_epoch_ms)"]),
        "optimistic_retries_are_bounded": "max_optimistic_retries: usize" in service and "max_optimistic_retries: 4" in service,
        "quorum_target_state_is_derived_from_authoritative_snapshot": "gate.approved_count" in service and "gate.required_approvals" in service and "WorkflowState::Resuming" in service,
        "final_decisions_emit_durable_wakeup": "next_state != WorkflowState::WaitingForApproval" in service and "reason: WakeupReason::parse(\"approval-resolved\")" in service,
        "decision_event_is_bounded_and_auditable": "workflow.approval.decided" in service and "policy_version" in service and "principal_id" in service,
        "expiry_sweeper_has_bounded_batch": "validate_page_size(max_batch_size)?" in service and "requested_limit.min(self.max_batch_size)" in service,
        "postgres_gate_snapshot_uses_scoped_count_and_db_clock": all(x in pg for x in ["impl ApprovalOperationsStore for PgWorkflowStorage", "COUNT(a.idempotency_id) FILTER", "Self::db_now_ms(&mut tx)"]),
        "mysql_gate_snapshot_uses_scoped_count_and_db_clock": all(x in mysql for x in ["impl ApprovalOperationsStore for MySqlWorkflowStorage", "COUNT(CASE WHEN a.approved=TRUE THEN 1 END)", "Self::db_now_ms(&mut tx)"]),
        "postgres_decision_lookup_is_scope_idempotency_qualified": "SELECT record_payload FROM platform_workflow_approvals" in pg and "idempotency_id=$5" in pg,
        "mysql_decision_lookup_is_scope_idempotency_qualified": "SELECT record_payload FROM platform_workflow_approvals" in mysql and "idempotency_id=?" in mysql,
        "postgres_expiry_uses_database_clock_and_instance_gate_lock_order": all(x in pg for x in ["expires_at <= clock_timestamp()", "SELECT record_payload FROM platform_workflow_instances", "FOR UPDATE", "FROM platform_workflow_approval_gates", "SET resolved_at=clock_timestamp()"]),
        "mysql_expiry_uses_database_clock_and_instance_gate_lock_order": all(x in mysql for x in ["expires_at<=UTC_TIMESTAMP(6)", "SELECT record_payload FROM platform_workflow_instances", "FOR UPDATE", "FROM platform_workflow_approval_gates", "SET resolved_at=UTC_TIMESTAMP(6)"]),
        "expiry_fails_only_waiting_for_approval_instances": all(x in pg and x in mysql for x in ["instance.state == WorkflowState::WaitingForApproval", "instance.state = WorkflowState::Failed"]),
        "expiry_event_is_committed_with_state_and_gate": all(x in pg and x in mysql for x in ["workflow.approval.expired", "Self::insert_event(&mut tx, cols, &event).await?", "tx.commit().await"]),
        "postgres_expiry_index_is_partial_and_reversible": "WHERE resolved_at IS NULL" in pg_up and "DROP INDEX IF EXISTS ix_kf06_approval_expiry_due" in pg_down,
        "mysql_expiry_index_is_reversible": "CREATE INDEX ix_kf06_approval_expiry_due" in my_up and "DROP INDEX ix_kf06_approval_expiry_due ON" in my_down,
        "migration_is_registered": "20261121000008_kf06_approval_expiry_index" in manifest,
        "event_wait_signal_matching_remains_open_after_timer_deadline_source_slice": all(x in backlog for x in ["CONT-05-03-02-01 — Bounded timer worker, suspension/resume and absolute workflow deadlines (source candidate)", "CONT-05-03-02-02 — Durable event-wait registration and signal matching (source candidate)"]),
        "runbook_and_qualification_separate_source_from_runtime": all(x in qualification for x in ["SOURCE_CONFORMANCE_ONLY", "NOT_RUN", "not runtime or production accepted"]) and all(x in runbook.lower() for x in ["verified host authentication", "database time", "dual control"]),
        "rust_unit_tests_cover_quorum_dual_control_and_expiry": all(x in service for x in ["approval_quorum_resumes_only_after_required_votes", "dual_control_gate_requires_multiple_distinct_approvers", "approval_snapshot_rejects_votes_above_the_persisted_quorum", "expired_gate_is_detected_from_database_snapshot"]),
    }
    passed = sum(checks.values())
    return {
        "phase": "KF06",
        "increment": "CONT-05-03-01",
        "status": "SOURCE_CONFORMANCE_ONLY",
        "checks": {"passed": passed, "failed": len(checks) - passed, "total": len(checks), "results": checks},
        "runtime_gates": {
            "rust_build_rustfmt_clippy_tokio": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
            "postgres_approval_and_expiry_races": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "mysql_approval_and_expiry_races": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "host_authentication_and_authorizer_wiring": "NOT_INTEGRATED",
            "tenant_platform_adversarial_api_matrix": "NOT_RUN",
            "policy_rollover_and_dual_control_e2e": "NOT_RUN",
            "timer_event_wait_suspension_resume_deadline": "DEFERRED_TO_CONT05_03_02",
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
