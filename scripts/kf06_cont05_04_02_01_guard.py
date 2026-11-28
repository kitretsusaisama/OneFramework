#!/usr/bin/env python3
"""KF06 CONT-05-04-02-01 source-conformance guard; not Rust/SQL runtime proof."""
from __future__ import annotations

import argparse
import json
import tomllib
from pathlib import Path
from typing import Any


def read(root: Path, rel: str) -> str:
    path = root / rel
    return path.read_text(encoding="utf-8") if path.is_file() else ""


def run_checks(root: Path) -> dict[str, Any]:
    service = read(root, "crates/platform-services/src/workflows/operator_recovery_execution.rs")
    workflow_mod = read(root, "crates/platform-services/src/workflows/mod.rs")
    pg = read(root, "crates/adapters/src/database/postgres/workflow_storage/operator_recovery.rs")
    mysql = read(root, "crates/adapters/src/database/mysql/workflow_storage/operator_recovery.rs")
    pg_fence = read(root, "crates/adapters/src/database/postgres/fencing.rs")
    my_fence = read(root, "crates/adapters/src/database/mysql/fencing.rs")
    pg_parent = read(root, "crates/adapters/src/database/postgres/workflow_storage.rs")
    my_parent = read(root, "crates/adapters/src/database/mysql/workflow_storage.rs")
    audit_ops = read(root, "crates/platform-services/src/workflows/operator_recovery_ops.rs")
    backlog = read(root, "BACKLOG.md")
    design = read(root, "docs/engineering/KF06_CONT05_04_02_01_FENCED_EXECUTION_CLAIMS.md")
    qual = read(root, "docs/engineering/KF06_CONT05_04_02_01_QUALIFICATION.md")
    runbook = read(root, "docs/runbooks/KF06_RECOVERY_EXECUTION.md")

    name = "20261122000012_kf06_recovery_execution"
    paths = {
        "up": f"database/migrations-pairs/{name}.up.sql",
        "down": f"database/migrations-pairs/{name}.down.sql",
        "mysql_up": f"database/migrations-pairs/{name}.mysql.up.sql",
        "mysql_down": f"database/migrations-pairs/{name}.mysql.down.sql",
    }
    pg_up, pg_down, my_up, my_down = (read(root, paths[k]) for k in ("up", "down", "mysql_up", "mysql_down"))
    try:
        manifest = tomllib.loads(read(root, "database/migrations-pairs/manifest.toml"))
        rows = [row for row in manifest.get("migration", []) if row.get("name") == name]
        manifest_ok = len(rows) == 1 and rows[0] == {"name": name, **{key: Path(value).name for key, value in paths.items()}}
    except (tomllib.TOMLDecodeError, KeyError, TypeError):
        manifest_ok = False

    pg_lock_helper = pg[pg.find("async fn lock_and_validate_recovery_action_tx"):pg.find("fn execution_token")]
    my_lock_helper = mysql[mysql.find("async fn lock_and_validate_recovery_action_tx"):mysql.find("fn execution_token")]

    checks = {
        "service_module_and_public_exports_exist": "pub mod operator_recovery_execution;" in workflow_mod and "pub use operator_recovery_execution" in workflow_mod and "WorkflowRecoveryExecutionService" in workflow_mod,
        "execution_states_and_certainty_outcomes_are_typed": all(value in service for value in ["Claimed", "Retryable", "Completed", "Indeterminate", "Failed", "RetryableNotAccepted", "PermanentFailure"]),
        "attempt_budget_is_bounded": "MAX_RECOVERY_EXECUTION_ATTEMPTS: u8 = 5" in service and "attempt_number > MAX_RECOVERY_EXECUTION_ATTEMPTS" in service,
        "claim_request_id_is_host_supplied_and_non_nil": "execution_id: Uuid," in service and "if execution_id.is_nil()" in service and "execution_id,\n            claim_token: Uuid::now_v7()" in service,
        "worker_identity_is_host_authenticated": "AuthenticatedWorkflowRecoveryWorker: AuthenticatedWorkflowActor" in service and "fn worker_id(&self) -> &WorkerId" in service,
        "worker_authorization_pins_policy_version": "WorkflowRecoveryExecutionAuthorizer" in service and "grant.policy_version != action.policy_version" in service and "action.policy_version != execution.policy_version" in service,
        "scope_and_worker_are_bound_on_claim_and_followup": all(value in service for value in ["actor.workflow_scope()", "actor.principal_id()", "actor.worker_id()", "record.worker_principal != actor.principal_id()"]),
        "claim_heartbeat_and_finish_are_service_mediated": all(value in service for value in ["pub async fn claim(", "pub async fn heartbeat(", "pub async fn finish(", "self.authorize(actor, &action).await?"]),
        "terminal_outcomes_require_evidence": "|| self.outcome_evidence.is_none()" in service and "if evidence.is_none()" in service,
        "claimed_records_cannot_carry_terminal_metadata": "self.outcome_evidence.is_some()" in service and "self.lease_expires_at_epoch_ms <= self.updated_at_epoch_ms" in service,
        "terminal_record_timestamps_are_canonical": "self.finished_at_epoch_ms != Some(self.updated_at_epoch_ms)" in service and "self.lease_expires_at_epoch_ms != self.updated_at_epoch_ms" in service,
        "expiry_outcome_evidence_points_to_immutable_audit_event": all(value in pg for value in ["Result<Uuid, WorkflowPortError>", "recovery_audit_evidence_reference(audit_event_id)", "Some(reason), None"]) and all(value in mysql for value in ["Result<Uuid, WorkflowPortError>", "recovery_audit_evidence_reference(audit_event_id)", "Some(reason), None"]),
        "expired_claims_are_indeterminate_not_retryable": "Expired claims become Indeterminate" in service and "WorkflowRecoveryExecutionStatus::Indeterminate" in service,
        "sweeper_batch_is_bounded": "MAX_RECOVERY_EXECUTION_SWEEP_BATCH: usize = 500" in service and "validate_page_size(requested_limit)" in service,
        "postgres_and_mysql_execution_store_impls_exist": "impl WorkflowOperatorRecoveryExecutionStore for PgWorkflowStorage" in pg and "impl WorkflowOperatorRecoveryExecutionStore for MySqlWorkflowStorage" in mysql,
        "postgres_claim_rechecks_workflow_state_deadline_and_quorum": all(value in pg for value in ["deadline_at IS NULL", "WorkflowRecoveryActionStatus::Approved", "expected_run_generation.get()", "expected_instance_version.get()", "recovery approval quorum recheck"]),
        "mysql_claim_rechecks_workflow_state_deadline_and_quorum": all(value in mysql for value in ["deadline_at IS NULL", "WorkflowRecoveryActionStatus::Approved", "expected_run_generation.get()", "expected_instance_version.get()", "recovery approval quorum recheck"]),
        "both_adapters_lock_instance_before_action_and_execution": "instance -> action -> execution -> KF05 authority" in pg_lock_helper and "instance -> action -> execution -> KF05 authority" in my_lock_helper and pg_lock_helper.find("platform_workflow_instances") < pg_lock_helper.find("fetch_action_tx") and my_lock_helper.find("platform_workflow_instances") < my_lock_helper.find("fetch_action_tx"),
        "postgres_reuses_existing_kf05_authority": all(value in pg for value in ["PgFencingAuthority::allocate_in_transaction", "PgFencingAuthority::renew_in_transaction", "PgFencingAuthority::release_in_transaction", "PgFencingAuthority::check_and_advance_resource_fence"]),
        "mysql_reuses_existing_kf05_authority": all(value in mysql for value in ["MySqlFencingAuthority::allocate_in_transaction", "MySqlFencingAuthority::renew_in_transaction", "MySqlFencingAuthority::release_in_transaction", "MySqlFencingAuthority::check_and_advance_resource_fence"]),
        "fencing_authority_validates_live_epoch_and_ttl": "lease_expires_at > clock_timestamp()" in pg_fence and "lease_expires_at > UTC_TIMESTAMP(6)" in my_fence,
        "execution_fence_is_explicitly_not_domain_resource_fence": "fences this execution projection only" in service and "not a globally comparable resource token" in design,
        "resource_authority_namespace_binds_instance_and_action": "fn recovery_execution_lock_id(instance_id: Uuid, action_id: WorkflowRecoveryActionId)" in pg and "operator-recovery-execution:{}:{}" in pg and "fn recovery_execution_lock_id(instance_id: Uuid, action_id: WorkflowRecoveryActionId)" in mysql and "operator-recovery-execution:{}:{}" in mysql,
        "claim_and_heartbeat_horizons_do_not_cross_approval_or_deadline": "ensure_recovery_lease_horizon_tx" in pg and "ensure_recovery_lease_horizon_tx" in mysql and pg.count("ensure_recovery_lease_horizon_tx(&mut tx") >= 2 and mysql.count("ensure_recovery_lease_horizon_tx(&mut tx") >= 2,
        "per_attempt_history_table_exists_in_both_migrations": "CREATE TABLE platform_workflow_recovery_execution_attempts" in pg_up and "CREATE TABLE platform_workflow_recovery_execution_attempts" in my_up,
        "attempt_history_has_unique_request_and_action_attempt_keys": all(value in pg_up for value in ["PRIMARY KEY (scope_kind,tenant_scope_id,execution_id)", "UNIQUE (scope_kind,tenant_scope_id,instance_id,action_id,attempt_number)"]) and all(value in my_up for value in ["PRIMARY KEY(scope_kind,tenant_scope_id,execution_id)", "UNIQUE KEY uq_kf06_recovery_attempt_number"]),
        "attempt_history_is_scoped_and_restrictively_referenced": "FOREIGN KEY (scope_kind,tenant_scope_id,instance_id,action_id)" in pg_up and "FOREIGN KEY(scope_kind,tenant_scope_id,instance_id,action_id)" in my_up and "ON DELETE RESTRICT" in pg_up and "ON DELETE RESTRICT" in my_up,
        "attempt_history_is_rls_protected_in_postgres": "ALTER TABLE platform_workflow_recovery_execution_attempts ENABLE ROW LEVEL SECURITY" in pg_up and "tenant_isolation_platform_workflow_recovery_execution_attempts" in pg_up,
        "mysql_scope_limit_is_explicit": "fixed adapter scope predicates" in my_up and "shared database credential" in design or "shared credential" in my_up,
        "same_request_replay_uses_prior_attempt_record": "fetch_execution_attempt_tx(&mut tx, cols, command.execution_id, false)" in pg and "fetch_execution_attempt_tx(&mut tx, cols, command.execution_id, false)" in mysql and "return Ok(existing)" in pg and "return Ok(existing)" in mysql,
        "new_retry_attempt_has_its_own_creation_time": "created_at_epoch_ms: now" in pg and "created_at_epoch_ms: now" in mysql,
        "current_projection_created_at_tracks_latest_attempt": "created_at=EXCLUDED.created_at" in pg and "created_at=DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND)" in mysql,
        "reused_request_identity_conflict_is_fail_closed": "existing.worker_id != command.worker_id" in pg and "existing.worker_id != command.worker_id" in mysql and "IdempotencyConflict" in pg and "IdempotencyConflict" in mysql,
        "heartbeat_finish_validate_full_owner_identity": all(value in pg for value in ["current.scope != command.execution.scope", "current.policy_version != command.execution.policy_version"]) and all(value in mysql for value in ["current.scope != command.execution.scope", "current.policy_version != command.execution.policy_version"]),
        "claim_idempotency_fails_on_orphaned_attempt_projection": "if previous.is_none()" in pg and "if previous.is_none()" in mysql,
        "attempt_history_updated_on_claim_renew_finish_and_expiry": all(value in pg for value in ["persist_execution_attempt_tx(&mut tx, cols, &record)", "persist_execution_attempt_tx(&mut tx, cols, &current)", "persist_execution_attempt_tx(&mut tx, cols, &execution)"]) and all(value in mysql for value in ["persist_execution_attempt_tx(&mut tx, cols, &record)", "persist_execution_attempt_tx(&mut tx, cols, &current)", "persist_execution_attempt_tx(&mut tx, cols, &execution)"]),
        "retry_budget_only_advances_from_retryable_not_accepted": all(value in pg for value in ["record.status == WorkflowRecoveryExecutionStatus::Retryable", "WorkflowRecoveryExecutionOutcome::RetryableNotAccepted"]) and all(value in mysql for value in ["record.status == WorkflowRecoveryExecutionStatus::Retryable", "WorkflowRecoveryExecutionOutcome::RetryableNotAccepted"]),
        "expired_projection_reconciliation_never_auto_reclaims": all(value in pg for value in ["execution_lease_expired", "WorkflowRecoveryExecutionStatus::Indeterminate"]) and all(value in mysql for value in ["execution_lease_expired", "WorkflowRecoveryExecutionStatus::Indeterminate"]),
        "expiry_sweeper_rejects_orphan_and_mismatched_projection": all(value in pg for value in [".ok_or(WorkflowPortError::NotFound)?", "execution.scope != *scope", "execution.instance_id != WorkflowInstanceId(instance_id)"]) and all(value in mysql for value in [".ok_or(WorkflowPortError::NotFound)?", "execution.scope != *scope", "execution.instance_id != platform_services::workflows::WorkflowInstanceId(instance_id)"]),
        "audit_event_vocabulary_covers_execution_transitions": all(value in audit_ops for value in ["execution_claimed", "execution_completed", "execution_retryable", "execution_indeterminate", "execution_failed"]),
        "postgres_audit_constraint_expanded": "execution_indeterminate" in pg_up and "execution_claimed" in pg_up,
        "mysql_audit_constraint_expanded": "execution_indeterminate" in my_up and "execution_claimed" in my_up,
        "down_migrations_drop_attempts_before_projection": pg_down.find("DROP TABLE platform_workflow_recovery_execution_attempts") < pg_down.find("DROP TABLE platform_workflow_recovery_executions") and my_down.find("DROP TABLE platform_workflow_recovery_execution_attempts") < my_down.find("DROP TABLE platform_workflow_recovery_executions"),
        "migration_manifest_registers_one_v12_pair": manifest_ok and all((root / path).is_file() for path in paths.values()),
        "root_migration_mirrors_match_pair_up_scripts": read(root, "database/migrations/20261122000012_kf06_recovery_execution.sql") == pg_up and read(root, "database/migrations-mysql/20261122000012_kf06_recovery_execution.sql") == my_up,
        "adapter_modules_are_registered": "mod operator_recovery;" in pg_parent and "mod operator_recovery;" in my_parent,
        "documentation_distinguishes_claim_from_business_operation": "No operation handler or business-resource mutation is executed" in design and "CONT-05-04-02-02" in design,
        "docs_cover_request_id_and_expiry_uncertainty": all(value in design for value in ["stable, non-nil `execution_id`", "execution_attempts", "Indeterminate"]) and "reuse the same `execution_id`" in runbook,
        "qualification_backlog_and_runbook_keep_runtime_gates_open": all(value in qual for value in ["NOT_ACCEPTED_BLOCKED", "Not qualified", "live PostgreSQL/MySQL"]) and "CONT-05-04-02-01" in backlog and "NOT_ACCEPTED_BLOCKED" in backlog and "Do not" in runbook,
    }
    passed = sum(bool(value) for value in checks.values())
    return {
        "phase": "KF06",
        "increment": "CONT-05-04-02-01",
        "status": "SOURCE_CONFORMANCE_ONLY",
        "checks": {"passed": passed, "failed": len(checks) - passed, "total": len(checks), "results": checks},
        "runtime_gates": {
            "rust_fmt_build_test_clippy": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
            "postgres_clean_install_upgrade_rollback_rls_concurrency": "NOT_RUN_LIVE_ENDPOINT_REQUIRED",
            "mysql_clean_install_upgrade_rollback_concurrency": "NOT_RUN_LIVE_ENDPOINT_REQUIRED",
            "host_identity_and_pinned_policy_provider": "NOT_INTEGRATED",
            "host_worker_claim_and_expiry_loop": "NOT_INTEGRATED",
            "operation_specific_recovery_handlers_and_atomic_domain_outbox_commit": "NEXT_INCREMENT",
            "multi_process_chaos_and_failover": "NOT_RUN",
            "performance_benchmarks_and_slos": "NOT_RUN",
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
