#!/usr/bin/env python3
"""KF06 CONT-05-03-02-01 source checks; not Rust or live SQL qualification."""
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
    contracts = read(root, "crates/platform-services/src/workflows/contracts.rs")
    timer_ops = read(root, "crates/platform-services/src/workflows/timer_ops.rs")
    module = read(root, "crates/platform-services/src/workflows/mod.rs")
    facade = read(root, "crates/platform-services/src/lib.rs")
    pg = read(root, "crates/adapters/src/database/postgres/workflow_storage.rs")
    mysql = read(root, "crates/adapters/src/database/mysql/workflow_storage.rs")
    backlog = read(root, "BACKLOG.md")
    design = read(root, "docs/engineering/KF06_CONT05_03_02_01_TIMER_DEADLINE_OPERATIONS.md")
    qualification = read(root, "docs/engineering/KF06_CONT05_03_02_01_QUALIFICATION.md")
    runbook = read(root, "docs/runbooks/KF06_TIMER_OPERATIONS.md")
    pg_up_rel = "database/migrations-pairs/20261121000009_kf06_timer_deadline_control.up.sql"
    pg_down_rel = "database/migrations-pairs/20261121000009_kf06_timer_deadline_control.down.sql"
    my_up_rel = "database/migrations-pairs/20261121000009_kf06_timer_deadline_control.mysql.up.sql"
    my_down_rel = "database/migrations-pairs/20261121000009_kf06_timer_deadline_control.mysql.down.sql"
    pg_up, pg_down = read(root, pg_up_rel), read(root, pg_down_rel)
    my_up, my_down = read(root, my_up_rel), read(root, my_down_rel)
    manifest_text = read(root, "database/migrations-pairs/manifest.toml")
    try:
        manifest = tomllib.loads(manifest_text)
        migration = next(x for x in manifest.get("migration", []) if x.get("name") == "20261121000009_kf06_timer_deadline_control")
        manifest_ok = migration == {
            "name": "20261121000009_kf06_timer_deadline_control",
            "up": "20261121000009_kf06_timer_deadline_control.up.sql",
            "down": "20261121000009_kf06_timer_deadline_control.down.sql",
            "mysql_up": "20261121000009_kf06_timer_deadline_control.mysql.up.sql",
            "mysql_down": "20261121000009_kf06_timer_deadline_control.mysql.down.sql",
        }
    except (tomllib.TOMLDecodeError, StopIteration):
        manifest_ok = False

    pg_deadline = pg[pg.find("impl WorkflowDeadlineStore for PgWorkflowStorage"):]
    mysql_deadline = mysql[mysql.find("impl WorkflowDeadlineStore for MySqlWorkflowStorage"):]
    pg_lease = pg[pg.find("impl WorkflowExecutionLeaseStore for PgWorkflowStorage"):pg.find("impl DurableWorkflowExecutionLeaseStore for PgWorkflowStorage")]
    mysql_lease = mysql[mysql.find("impl WorkflowExecutionLeaseStore for MySqlWorkflowStorage"):mysql.find("impl DurableWorkflowExecutionLeaseStore for MySqlWorkflowStorage")]
    pg_resource_fence = pg[pg.find("pub async fn verify_compensation_workflow_fence_in_transaction"):pg.find("    fn columns(", pg.find("pub async fn verify_compensation_workflow_fence_in_transaction"))]
    mysql_resource_fence = mysql[mysql.find("pub async fn verify_compensation_workflow_fence_in_transaction"):mysql.find("    fn columns(", mysql.find("pub async fn verify_compensation_workflow_fence_in_transaction"))]
    pg_timer = pg[pg.find("impl TimerStore for PgWorkflowStorage"):pg.find("impl WorkflowDeadlineStore for PgWorkflowStorage")]
    mysql_timer = mysql[mysql.find("impl TimerStore for MySqlWorkflowStorage"):mysql.find("impl WorkflowDeadlineStore for MySqlWorkflowStorage")]
    pg_timer_renew = pg_timer[pg_timer.find("fn renew_claim"):pg_timer.find("fn complete_claim")]
    mysql_timer_renew = mysql_timer[mysql_timer.find("fn renew_claim"):mysql_timer.find("fn complete_claim")]
    pg_timer_complete = pg_timer[pg_timer.find("fn complete_claim"):pg_timer.find("fn cancel")]
    mysql_timer_complete = mysql_timer[mysql_timer.find("fn complete_claim"):mysql_timer.find("fn cancel")]
    pg_create = pg[pg.find("impl WorkflowRepository for PgWorkflowStorage"):pg.find("impl WorkflowExecutionLeaseStore for PgWorkflowStorage")]
    mysql_create = mysql[mysql.find("impl WorkflowRepository for MySqlWorkflowStorage"):mysql.find("impl WorkflowExecutionLeaseStore for MySqlWorkflowStorage")]

    checks = {
        "timer_ops_module_is_exported_from_workflows_and_platform_facade": all(x in module for x in ["pub mod timer_ops;", "pub use timer_ops", "WorkflowTimerWorker"]) and all(x in facade for x in ["WorkflowTimerWorker", "WorkflowDeadlineSweeper", "WorkflowDeadlineStore", "WorkflowDeadlineExpiryRecord"]),
        "deadline_store_and_expiry_record_are_typed_contracts": all(x in contracts for x in ["pub struct WorkflowDeadlineExpiryRecord", "pub trait WorkflowDeadlineStore", "terminal_state: WorkflowState", "deadline_at_epoch_ms: u64"]),
        "timer_worker_configuration_is_bounded": all(x in timer_ops for x in ["max_concurrency > 128", "max_concurrency > self.batch_size", "heartbeat_interval_ms >= self.lease_ttl_ms / 2", "processing_deadline_ms > 24 * 60 * 60 * 1_000"]),
        "timer_worker_never_claims_more_than_it_can_start": "let claim_limit = self.config.batch_size.min(self.config.max_concurrency);" in timer_ops,
        "timer_worker_uses_bounded_join_set_concurrency": "while tasks.len() < self.config.max_concurrency" in timer_ops and "JoinSet::new()" in timer_ops,
        "timer_event_builder_is_documented_pure": "deterministic and" in timer_ops and "side-effect-free" in timer_ops and "network calls and domain mutations belong after" in timer_ops,
        "timer_heartbeat_renews_exact_claim": "store.renew_claim(claim, config.lease_ttl_ms)" in timer_ops,
        "timer_heartbeat_and_completion_obey_processing_deadline": timer_ops.count("tokio::time::timeout_at(") >= 2,
        "completion_uses_latest_renewed_claim": "completion.claim = claim;" in timer_ops,
        "event_identity_is_deterministic_and_generation_scoped": "Uuid::new_v5(&Uuid::NAMESPACE_OID" in timer_ops and "kf06.timer.fired.v1|{}|{}|{}|{}" in timer_ops,
        "timer_and_event_wait_timeout_mappings_are_explicit": all(x in timer_ops for x in ["workflow.timer.fired", "timer.elapsed", "workflow.event_wait.timed_out", "event.wait.timeout"]),
        "timer_worker_unit_tests_cover_identity_timeout_and_bounds": all(x in timer_ops for x in ["timer_event_identity_is_stable_for_the_same_claim", "timer_event_identity_changes_with_timer_generation", "default_timer_builder_emits_one_deterministic_scoped_event_and_wakeup", "timeout_timer_uses_event_wait_timeout_contract", "timer_worker_configuration_rejects_unbounded_or_unsafe_heartbeat"]),
        "timer_contract_requires_exact_claim_lifecycle_and_atomic_completion": all(x in contracts for x in ["fn claim_due<'a>", "fn renew_claim<'a>", "fn complete_claim<'a>", "Atomically mark the exact claim fired, append its timer event and enqueue its wake-up"]),
        "postgres_timer_completion_checks_exact_live_claim_and_commits_event_wakeup": all(x in pg_timer for x in ["status='claimed'", "lease_id=$5", "owner_id=$6", "fence_generation=$7", "lease_expires_at>clock_timestamp()", "Self::insert_event(&mut tx,cols,&event)", "Self::insert_wakeup(&mut tx,cols,&completion.wakeup)", "tx.commit().await.map_err(pg_error)"]),
        "mysql_timer_completion_checks_exact_live_claim_and_commits_event_wakeup": all(x in mysql_timer for x in ["status='claimed'", "lease_id=?", "owner_id=?", "fence_generation=?", "lease_expires_at>UTC_TIMESTAMP(6)", "Self::insert_event(&mut tx,cols,&event)", "Self::insert_wakeup(&mut tx,cols,&completion.wakeup)", "tx.commit().await.map_err(mysql_error)"]),
        "postgres_timer_claim_uses_database_clock_generation_and_skip_locked": all(x in pg_timer for x in ["due_at<=clock_timestamp()", "fence_generation", "FOR UPDATE SKIP LOCKED", "lease_expires_at=clock_timestamp()"]),
        "mysql_timer_claim_uses_database_clock_generation_and_skip_locked": all(x in mysql_timer for x in ["due_at<=UTC_TIMESTAMP(6)", "fence_generation", "FOR UPDATE SKIP LOCKED", "lease_expires_at=DATE_ADD(UTC_TIMESTAMP(6)"]),
        "timer_claim_loads_authoritative_due_timestamp_from_database": all(x in pg_timer for x in ["AS due_at_ms", 'try_get("due_at_ms")']) and all(x in mysql_timer for x in ["AS due_at_ms", 'try_get("due_at_ms")']),
        "timer_claim_excludes_old_generation_terminal_suspended_and_expired_work": all(x in pg_timer for x in ["i.run_generation=platform_workflow_timers.run_generation", "i.state IN ('completed','failed','cancelled','quarantined','suspended')", "i.deadline_at>clock_timestamp()"] ) and all(x in mysql_timer for x in ["i.run_generation=t.run_generation", "i.state<>'suspended'", "i.state NOT IN ('completed','failed','cancelled','quarantined')", "i.deadline_at>UTC_TIMESTAMP(6)"]),
        "workflow_timer_generation_must_match_current_run": "timer.generation != expected_generation" in pg and "timer.generation != expected_generation" in mysql and "timer.generation.get() != 1" in contracts,
        "timer_scheduling_is_rejected_for_terminal_transitions": "self.new_state.is_terminal()" in contracts and "self.next_state.is_terminal()" in contracts,
        "postgres_suspend_resume_uses_database_clock_and_remaining_delay": all(x in pg for x in ["status='suspended'", "remaining_ms=GREATEST(0,floor(extract(epoch FROM (due_at-clock_timestamp()))*1000)::bigint)", "due_at=clock_timestamp()+(COALESCE(remaining_ms,0)*interval '1 millisecond')"]),
        "mysql_suspend_resume_uses_database_clock_and_remaining_delay": all(x in mysql for x in ["status='suspended'", "TIMESTAMPDIFF(MICROSECOND,UTC_TIMESTAMP(6),due_at)", "DATE_ADD(UTC_TIMESTAMP(6),INTERVAL (COALESCE(remaining_ms,0)*1000) MICROSECOND)"]),
        "terminal_workflow_transitions_cancel_all_live_timer_states": all(x in pg for x in ["status IN ('pending','claimed','suspended')", "SET status='cancelled'"]) and all(x in mysql for x in ["status IN ('pending','claimed','suspended')", "SET status='cancelled'"]),
        "postgres_deadline_is_derived_from_pinned_manifest_and_database_clock": all(x in pg_create for x in ["SELECT definition_digest,manifest", "Self::db_now_ms(&mut tx)", "manifest.max_runtime_ms", "deadline_at", "INSERT INTO platform_workflow_execution_leases"]),
        "mysql_deadline_is_derived_from_pinned_manifest_and_utc_database_clock": all(x in mysql_create for x in ["SELECT definition_digest,manifest", "Self::db_now_ms(&mut tx)", "manifest.max_runtime_ms", "DATE_ADD('1970-01-01 00:00:00', INTERVAL ? MICROSECOND)", "INSERT INTO platform_workflow_execution_leases"]),
        "deadline_candidate_discovery_is_unlocked_and_bounded": all(x in pg_deadline for x in ["candidate scan only, deliberately without row locks", "LIMIT $3", "fetch_all(&mut *scan_tx)"]) and all(x in mysql_deadline for x in ["Candidate discovery intentionally takes no locks", "LIMIT ?", "fetch_all(&self.pool)"]),
        "deadline_sweep_lock_order_is_lease_then_instance_then_attempt": all(x in pg_deadline for x in ["workflow_execution_leases", "FOR UPDATE", "platform_workflow_instances", "platform_workflow_step_attempts", "platform_workflow_compensations"]) and pg_deadline.find("SELECT instance_id FROM platform_workflow_execution_leases") < pg_deadline.find("SELECT record_payload,floor(") < pg_deadline.find("platform_workflow_step_attempts") < pg_deadline.find("platform_workflow_compensations"),
        "mysql_deadline_sweep_lock_order_is_lease_then_instance_then_attempt": all(x in mysql_deadline for x in ["workflow_execution_leases", "FOR UPDATE", "platform_workflow_instances", "platform_workflow_step_attempts", "platform_workflow_compensations"]) and mysql_deadline.find("SELECT instance_id FROM platform_workflow_execution_leases") < mysql_deadline.find("SELECT record_payload,") < mysql_deadline.find("platform_workflow_step_attempts") < mysql_deadline.find("platform_workflow_compensations"),
        "deadline_revalidates_under_database_clock_and_terminal_compare": all(x in pg_deadline for x in ["deadline_at<=clock_timestamp()", "state NOT IN ('completed','failed','cancelled','quarantined')"]) and all(x in mysql_deadline for x in ["deadline_at<=UTC_TIMESTAMP(6)", "state NOT IN ('completed','failed','cancelled','quarantined')"]),
        "running_step_and_compensation_outcomes_are_quarantined_as_indeterminate": all(x in pg_deadline for x in ["StepAttemptState::Indeterminate", "OutcomeCertainty::Indeterminate", "WorkflowState::Quarantined", "workflow.deadline.quarantined"]) and all(x in mysql_deadline for x in ["StepAttemptState::Indeterminate", "OutcomeCertainty::Indeterminate", "WorkflowState::Quarantined", "workflow.deadline.quarantined"]),
        "deadline_expiry_atomically_cancels_timers_revokes_lease_and_resolves_gates": all(x in pg_deadline for x in ["SET status='cancelled'", "UPDATE platform_workflow_execution_leases", "UPDATE platform_workflow_approval_gates", "Self::insert_event(&mut tx, cols, &event)", "tx.commit().await.map_err(pg_error)"]) and all(x in mysql_deadline for x in ["SET status='cancelled'", "UPDATE platform_workflow_execution_leases", "UPDATE platform_workflow_approval_gates", "Self::insert_event(&mut tx, cols, &event)", "tx.commit().await.map_err(mysql_error)"]),
        "deadline_terminal_record_distinguishes_failed_and_quarantined": all(x in pg_deadline for x in ["WorkflowState::Quarantined", "WorkflowState::Failed", "terminal_state,"]) and all(x in mysql_deadline for x in ["WorkflowState::Quarantined", "WorkflowState::Failed", "terminal_state,"]),
        "postgres_deadline_queries_set_tenant_rls_context": "Self::set_tenant_context(&mut scan_tx, scope).await?" in pg_deadline and "Self::set_tenant_context(&mut tx, scope).await?" in pg_deadline,
        "mysql_adapter_keeps_fixed_scope_predicates_for_all_deadline_paths": "let cols = self.columns(scope)?;" in mysql_deadline and mysql_deadline.count("scope_kind=? AND tenant_scope_id=?") >= 5,
        "postgres_timer_claim_renewal_locks_workflow_before_timer_and_rejects_expiry": all(x in pg_timer_renew for x in ["FOR SHARE", "deadline_at>clock_timestamp()", "state NOT IN ('completed','failed','cancelled','quarantined','suspended')", "instance_id=$5", "lease_expires_at>clock_timestamp()"]),
        "mysql_timer_claim_renewal_locks_workflow_before_timer_and_rejects_expiry": all(x in mysql_timer_renew for x in ["FOR SHARE", "deadline_at>UTC_TIMESTAMP(6)", "state NOT IN ('completed','failed','cancelled','quarantined','suspended')", "instance_id=?", "lease_expires_at>UTC_TIMESTAMP(6)"]),
        "postgres_timer_completion_revalidates_workflow_deadline_after_exact_event_replay_check": all(x in pg_timer_complete for x in ["deadline_at>clock_timestamp() AS deadline_live", "persisted_state", "if timer_status == \"fired\"", "if !deadline_live", "WorkflowPortError::IllegalTransition"]) and pg_timer_complete.find('if timer_status == \"fired\"') < pg_timer_complete.find("if !deadline_live"),
        "mysql_timer_completion_revalidates_workflow_deadline_after_exact_event_replay_check": all(x in mysql_timer_complete for x in ["deadline_at>UTC_TIMESTAMP(6) AS deadline_live", "persisted_state", "if timer_status==\"fired\"", "if !deadline_live", "WorkflowPortError::IllegalTransition"]) and mysql_timer_complete.find('if timer_status==\"fired\"') < mysql_timer_complete.find("if !deadline_live"),
        "postgres_execution_lease_acquire_and_renew_reject_deadline_or_terminal_instance": all(x in pg_lease for x in ["let (generation, live, admissible)", "if !admissible", "deadline_at>clock_timestamp()", "state NOT IN ('completed','failed','cancelled','quarantined')"]),
        "mysql_execution_lease_acquire_and_renew_reject_deadline_or_terminal_instance": all(x in mysql_lease for x in ["let (generation,live,admissible)", "if !admissible", "deadline_at>UTC_TIMESTAMP(6)", "state NOT IN ('completed','failed','cancelled','quarantined')"]),
        "postgres_resource_fence_holds_live_compensation_lease_and_instance_until_commit": all(x in pg_resource_fence for x in ["lease_expires_at > clock_timestamp()", "deadline_at>clock_timestamp()", "state='compensating'", "FOR SHARE"]),
        "mysql_resource_fence_holds_live_compensation_lease_and_instance_until_commit": all(x in mysql_resource_fence for x in ["lease_expires_at > UTC_TIMESTAMP(6)", "deadline_at>UTC_TIMESTAMP(6)", "state='compensating'", "FOR SHARE"]),
        "migration_pair_is_registered_with_four_forward_and_rollback_files": manifest_ok and all(Path(root / x).is_file() for x in [pg_up_rel, pg_down_rel, my_up_rel, my_down_rel]),
        "migration_backfills_deadline_and_lease_rows_with_bounded_manifest_fallback": all(x in pg_up for x in ["INSERT INTO platform_workflow_execution_leases", "deadline_at", "2592000000", "jsonb_typeof", "::numeric"]) and all(x in my_up for x in ["INSERT IGNORE INTO platform_workflow_execution_leases", "deadline_at", "2592000000", "JSON_TYPE", "DECIMAL(20,0)"]),
        "migration_adds_suspended_timer_constraints_and_deadline_index": all(x in pg_up for x in ["ix_kf06_workflow_deadline_due", "ck_kf06_workflow_timer_status_v2", "ck_kf06_workflow_timer_remaining", "'suspended'"]) and all(x in my_up for x in ["ix_kf06_workflow_deadline_due", "ck_kf06_timer_status_v2", "ck_kf06_timer_remaining", "'suspended'"]),
        "rollback_preserves_suspended_timer_delay_before_restoring_old_constraint": all(x in pg_down for x in ["UPDATE platform_workflow_timers", "status='pending'", "remaining_ms=NULL", "WHERE status='suspended'", "DROP COLUMN IF EXISTS remaining_ms"]) and all(x in my_down for x in ["UPDATE platform_workflow_timers", "status='pending'", "remaining_ms=NULL", "WHERE status='suspended'", "DROP COLUMN remaining_ms"]),
        "root_migration_copies_match_registered_pair_up_files": read(root, "database/migrations/20261121000009_kf06_timer_deadline_control.sql") == pg_up and read(root, "database/migrations-mysql/20261121000009_kf06_timer_deadline_control.sql") == my_up,
        "documentation_declares_runtime_gates_and_event_wait_scope_boundary": all(x in design for x in ["does not wire them into `eghil-host-worker`", "CONT-05-03-02-02", "database clock", "lock order"]) and all(x in qualification for x in ["source implementation candidate", "NOT_RUN", "NOT_ACCEPTED_BLOCKED", "event-wait registration"]) and all(x in runbook for x in ["deadline", "lease", "suspended", "quarantine"]),
        "backlog_keeps_native_runtime_and_event_wait_work_open": "CONT-05-03-02" in backlog and "CONT-06" in backlog,
    }
    passed = sum(bool(value) for value in checks.values())
    return {
        "phase": "KF06",
        "increment": "CONT-05-03-02-01",
        "status": "SOURCE_CONFORMANCE_ONLY",
        "checks": {"passed": passed, "failed": len(checks) - passed, "total": len(checks), "results": checks},
        "runtime_gates": {
            "rust_build_rustfmt_clippy_tokio": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
            "postgresql_migrations_row_locks_rls_and_races": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "mysql_migrations_row_locks_and_races": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "production_timer_loop_host_composition": "NOT_INTEGRATED",
            "durable_event_wait_registration_and_signal_matching": "DEFERRED_TO_CONT05_03_02_02",
            "multi_process_chaos_and_performance": "NOT_RUN",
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
