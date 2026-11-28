#!/usr/bin/env python3
"""KF06 CONT-05-03-02-02 source conformance checks; not Rust/SQL runtime proof."""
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
    ops = read(root, "crates/platform-services/src/workflows/event_wait_ops.rs")
    module = read(root, "crates/platform-services/src/workflows/mod.rs")
    facade = read(root, "crates/platform-services/src/lib.rs")
    pg = read(root, "crates/adapters/src/database/postgres/workflow_storage.rs")
    mysql = read(root, "crates/adapters/src/database/mysql/workflow_storage.rs")
    backlog = read(root, "BACKLOG.md")
    design = read(root, "docs/engineering/KF06_CONT05_03_02_02_EVENT_WAIT_SIGNAL_OPERATIONS.md")
    qualification_doc = read(root, "docs/engineering/KF06_CONT05_03_02_02_QUALIFICATION.md")
    runbook = read(root, "docs/runbooks/KF06_EVENT_WAIT_OPERATIONS.md")

    migration_name = "20261121000010_kf06_event_wait_signals"
    migration_paths = {
        "up": f"database/migrations-pairs/{migration_name}.up.sql",
        "down": f"database/migrations-pairs/{migration_name}.down.sql",
        "mysql_up": f"database/migrations-pairs/{migration_name}.mysql.up.sql",
        "mysql_down": f"database/migrations-pairs/{migration_name}.mysql.down.sql",
    }
    pg_up = read(root, migration_paths["up"])
    pg_down = read(root, migration_paths["down"])
    my_up = read(root, migration_paths["mysql_up"])
    my_down = read(root, migration_paths["mysql_down"])
    manifest_text = read(root, "database/migrations-pairs/manifest.toml")
    try:
        manifest = tomllib.loads(manifest_text)
        registered = next(x for x in manifest.get("migration", []) if x.get("name") == migration_name)
        manifest_ok = registered == {"name": migration_name, **{k: Path(v).name for k, v in migration_paths.items()}}
    except (tomllib.TOMLDecodeError, StopIteration):
        manifest_ok = False

    pg_event_wait = pg[pg.find("impl WorkflowEventWaitStore for PgWorkflowStorage"):]
    mysql_event_wait = mysql[mysql.find("impl WorkflowEventWaitStore for MySqlWorkflowStorage"):]
    pg_signal_accept = pg_event_wait[pg_event_wait.find("fn accept_signal"):pg_event_wait.find("fn expire_due_signals")]
    mysql_signal_accept = mysql_event_wait[mysql_event_wait.find("fn accept_signal"):mysql_event_wait.find("fn expire_due_signals")]
    pg_register = pg_event_wait[pg_event_wait.find("fn register_wait"):pg_event_wait.find("fn accept_signal")]
    mysql_register = mysql_event_wait[mysql_event_wait.find("fn register_wait"):mysql_event_wait.find("fn accept_signal")]
    pg_timer_complete = pg[pg.find("fn complete_claim"):pg.find("fn cancel", pg.find("fn complete_claim"))]
    mysql_timer_complete = mysql[mysql.find("fn complete_claim"):mysql.find("fn cancel", mysql.find("fn complete_claim"))]
    pg_transition = pg[pg.find("async fn apply_timer_state_transition"):pg.find("async fn pause_inserted_timer")]
    mysql_transition = mysql[mysql.find("async fn apply_timer_state_transition"):mysql.find("async fn pause_inserted_timer")]

    checks = {
        "event_wait_module_exported_from_module_and_platform_facade": all(x in module for x in ["pub mod event_wait_ops;", "pub use event_wait_ops", "WorkflowEventWaitService"]) and all(x in facade for x in ["WorkflowEventWaitStore", "WorkflowSignalAuthorizer", "WorkflowEventWaitService", "MAX_WORKFLOW_SIGNAL_PAYLOAD_BYTES"]),
        "typed_wait_and_signal_contracts_present": all(x in contracts for x in ["pub enum WorkflowEventWaitStatus", "pub struct WorkflowEventWaitRecord", "pub struct EventWaitRegistration", "pub enum WorkflowSignalStatus", "pub struct WorkflowSignalRecord", "pub struct WorkflowSignalCommand", "pub struct WorkflowSignalAcceptance"]),
        "matched_suspended_is_an_explicit_state": "MatchedSuspended" in contracts and "matched_suspended" in pg and "matched_suspended" in mysql,
        "wait_record_validation_binds_exact_status_shape": all(x in contracts for x in ["WorkflowEventWaitStatus::Waiting", "WorkflowEventWaitStatus::Matched | WorkflowEventWaitStatus::MatchedSuspended", "registered_by_fence_generation.get() == 0", "valid_event_correlation_key"]),
        "signal_payload_digest_is_recomputed_from_immutable_payload": "EffectRequestDigest::for_payload(&self.payload)" in contracts and "payload_digest" in contracts,
        "signal_retention_and_payload_limits_are_bounded": all(x in contracts for x in ["MAX_EVENT_WAIT_TIMEOUT_MS", "MAX_SIGNAL_RETENTION_MS", "MAX_EVENT_CORRELATION_KEY_BYTES", "MAX_WORKFLOW_SIGNAL_PAYLOAD_BYTES", "checked_add(self.retention_ms)"]),
        "signal_authorization_is_a_required_injected_port": "pub trait WorkflowSignalAuthorizer" in ops and "authorizer: Arc<dyn WorkflowSignalAuthorizer>" in ops,
        "signal_scope_and_producer_are_derived_from_authenticated_actor": "actor.workflow_scope().clone()" in ops and "actor.principal_id()" in ops and "pub struct WorkflowSignalRequest" in ops,
        "authorization_occurs_before_signal_store_access": ops.find("self.authorizer.authorize(") >= 0 and ops.find("self.authorizer.authorize(") < ops.find("self.store.accept_signal(command)") and "if !auth.allowed" in ops,
        "signal_replay_requires_actor_and_authorizer_before_any_store_lookup": ops.find("actor.principal_id()") < ops.find("self.authorizer.authorize(") < ops.find("self.store.accept_signal(command)"),
        "wait_registration_requires_exact_execution_lease": all(x in ops for x in ["lease.lease_id.is_nil()", "lease.fence_generation.get() == 0", "self.store.register_wait(registration)"]),
        "store_port_exposes_bounded_signal_expiry_and_wait_lookup": all(x in contracts for x in ["pub trait WorkflowEventWaitStore", "fn register_wait<'a>", "fn accept_signal<'a>", "fn expire_due_signals<'a>", "fn get_wait<'a>"]),
        "postgres_wait_registration_locks_lease_before_instance": all(x in pg_register for x in ["workflow_execution_leases", "lease_expires_at>clock_timestamp() FOR UPDATE", "platform_workflow_instances", "FOR UPDATE"]) and pg_register.find("workflow_execution_leases") < pg_register.find("platform_workflow_instances"),
        "mysql_wait_registration_locks_lease_before_instance": all(x in mysql_register for x in ["workflow_execution_leases", "lease_expires_at>UTC_TIMESTAMP(6) FOR UPDATE", "platform_workflow_instances", "FOR UPDATE"]) and mysql_register.find("workflow_execution_leases") < mysql_register.find("platform_workflow_instances"),
        "signal_and_wait_races_serialize_on_instance_row": all(x in pg_signal_accept for x in ["platform_workflow_instances", "FOR UPDATE"]) and all(x in mysql_signal_accept for x in ["platform_workflow_instances", "FOR UPDATE"]),
        "postgres_signal_timeout_wait_lock_order_is_instance_timer_wait": all(x in pg_signal_accept for x in ["instance -> timer -> wait", "candidate_wait_payload", "platform_workflow_timers", "SELECT record_payload FROM platform_workflow_event_waits", "FOR UPDATE"]) and pg_signal_accept.find("platform_workflow_instances") < pg_signal_accept.find("candidate_wait_payload") < pg_signal_accept.find("platform_workflow_timers") < pg_signal_accept.rfind("SELECT record_payload FROM platform_workflow_event_waits"),
        "mysql_signal_timeout_wait_lock_order_is_instance_timer_wait": all(x in mysql_signal_accept for x in ["instance -> timer -> wait", "candidate_wait_payload", "platform_workflow_timers", "SELECT record_payload FROM platform_workflow_event_waits", "FOR UPDATE"]) and mysql_signal_accept.find("platform_workflow_instances") < mysql_signal_accept.find("candidate_wait_payload") < mysql_signal_accept.find("platform_workflow_timers") < mysql_signal_accept.rfind("SELECT record_payload FROM platform_workflow_event_waits"),
        "signal_matching_checks_wait_expiry_and_timer_state_against_database": all(x in pg_signal_accept for x in ["expires_at>clock_timestamp()", "WorkflowEventWaitStatus::Waiting", "Some(\"pending\" | \"claimed\" | \"suspended\")"]) and all(x in mysql_signal_accept for x in ["expires_at>UTC_TIMESTAMP(6)", "WorkflowEventWaitStatus::Waiting", "Some(\"pending\" | \"claimed\" | \"suspended\")"]),
        "signal_before_wait_uses_bounded_fifo_pending_selection": all(x in pg_register for x in ["status='pending'", "expires_at>clock_timestamp()", "ORDER BY received_at,signal_id"]) and all(x in mysql_register for x in ["status='pending'", "expires_at>UTC_TIMESTAMP(6)", "ORDER BY received_at,signal_id"]),
        "signal_and_wait_idempotency_conflicts_are_explicit": all(x in pg_signal_accept for x in ["ON CONFLICT (scope_kind,tenant_scope_id,signal_id) DO NOTHING", "rows_affected() != 1", "IdempotencyConflict"]) and all(x in mysql_signal_accept for x in ["is_unique_violation()", "IdempotencyConflict"]),
        "signal_replay_compares_complete_immutable_content": all(x in pg_signal_accept for x in ["prior.scope == command.scope", "prior.producer_id == command.producer_id", "prior.payload == command.payload", "prior.retention_ms == command.retention_ms"]) and all(x in mysql_signal_accept for x in ["prior.scope == command.scope", "prior.producer_id == command.producer_id", "prior.payload == command.payload", "prior.retention_ms == command.retention_ms"]),
        "event_and_wakeup_commit_with_signal_and_wait_mutations": all(x in pg_signal_accept for x in ["Self::insert_event(&mut tx, cols, &event)", "Self::insert_wakeup(&mut tx, cols, &wakeup)", "tx.commit().await.map_err(pg_error)"]) and all(x in mysql_signal_accept for x in ["Self::insert_event(&mut tx, cols, &event)", "Self::insert_wakeup(&mut tx, cols, &wakeup)", "tx.commit().await.map_err(mysql_error)"]),
        "postgres_signal_timestamps_match_db_derived_json_receipt": all(x in pg_signal_accept for x in ["to_timestamp($15::double precision/1000.0)", "to_timestamp($16::double precision/1000.0)", "signal.received_at_epoch_ms", "signal.expires_at_epoch_ms"]),
        "mysql_signal_timestamps_match_db_derived_json_receipt": all(x in mysql_signal_accept for x in ["received_us", "expires_us", "DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND)", "signal.received_at_epoch_ms", "signal.expires_at_epoch_ms"]),
        "suspended_signal_match_defers_wakeup_until_explicit_resume": all(x in pg_signal_accept for x in ["WorkflowEventWaitStatus::MatchedSuspended", "defer_wakeup_until_resume", "if defer_wakeup_until_resume { None }"]) and all(x in mysql_signal_accept for x in ["WorkflowEventWaitStatus::MatchedSuspended", "defer_wakeup_until_resume", "if defer_wakeup_until_resume { None }"]),
        "resume_transition_releases_deferred_match_exactly_once": all(x in pg_transition for x in ["from == WorkflowState::Suspended && to == WorkflowState::Resuming", "status='matched_suspended'", "status='matched'", "Self::insert_wakeup"]) and all(x in mysql_transition for x in ["from == WorkflowState::Suspended && to == WorkflowState::Resuming", "status='matched_suspended'", "status='matched'", "Self::insert_wakeup"]),
        "timer_completion_validates_wait_and_timeout_timer_identity": all(x in pg_timer_complete for x in ["event_wait.timeout", "workflow.event_wait.timed_out", "timeout_timer_id", "WorkflowEventWaitStatus::TimedOut"]) and all(x in mysql_timer_complete for x in ["event_wait.timeout", "workflow.event_wait.timed_out", "timeout_timer_id", "WorkflowEventWaitStatus::TimedOut"]),
        "terminal_transition_cancels_waits_and_expires_pending_signals": all(x in pg_transition for x in ["status='cancelled'", "status='expired'", "status='waiting'"]) and all(x in mysql_transition for x in ["status='cancelled'", "status='expired'", "status='waiting'"]),
        "signal_expiry_sweep_is_bounded_and_skip_locked": all(x in pg_event_wait for x in ["validate_page_size(limit)", "expires_at<=clock_timestamp()", "FOR UPDATE SKIP LOCKED"]) and all(x in mysql_event_wait for x in ["validate_page_size(limit)", "expires_at<=UTC_TIMESTAMP(6)", "FOR UPDATE SKIP LOCKED"]),
        "postgres_expiry_and_get_paths_set_tenant_rls_context": all(x in pg_event_wait for x in ["Self::set_tenant_context(&mut tx, scope).await?"]),
        "mysql_paths_use_fixed_scope_and_explicit_tenant_predicates": all(x in mysql_event_wait for x in ["self.columns(scope)?", "scope_kind=? AND tenant_scope_id=?"]),
        "migration_manifest_registers_reversible_pg_and_mysql_pair": manifest_ok and all((root / p).is_file() for p in migration_paths.values()),
        "root_migration_mirrors_match_registered_up_scripts": read(root, "database/migrations/20261121000010_kf06_event_wait_signals.sql") == pg_up and read(root, "database/migrations-mysql/20261121000010_kf06_event_wait_signals.sql") == my_up,
        "migration_contains_wait_signal_indexes_and_rls": all(x in pg_up for x in ["platform_workflow_event_waits", "platform_workflow_signals", "uq_kf06_active_event_wait_instance", "ix_kf06_pending_workflow_signals", "ENABLE ROW LEVEL SECURITY", "GRANT SELECT, INSERT, UPDATE"]) and all(x in my_up for x in ["platform_workflow_event_waits", "platform_workflow_signals", "uq_kf06_active_event_wait_instance", "ix_kf06_pending_workflow_signals"]),
        "migration_supports_matched_suspended_status_width": "status varchar(24)" in pg_up and "status VARCHAR(24)" in my_up,
        "migration_rollbacks_drop_signal_before_wait": pg_down.find("DROP TABLE IF EXISTS platform_workflow_signals") < pg_down.find("DROP TABLE IF EXISTS platform_workflow_event_waits") and my_down.find("DROP TABLE IF EXISTS platform_workflow_signals") < my_down.find("DROP TABLE IF EXISTS platform_workflow_event_waits"),
        "documentation_and_runbook_state_host_and_runtime_boundaries": all(x in design for x in ["does not wire a production HTTP endpoint", "workflow instance -> timeout timer -> event wait", "MatchedSuspended", "exactly once"]) and all(x in qualification_doc for x in ["NOT_RUN", "NOT_ACCEPTED_BLOCKED", "multi-process", "host authentication"]) and all(x in runbook for x in ["fail-closed", "Timeout first:", "deadlock logs"]),
        "backlog_records_event_wait_source_work_and_open_runtime_gates": "CONT-05-03-02-02" in backlog and "Rust formatting/build/Clippy" in backlog and "CONT-06" in backlog,
    }
    passed = sum(bool(v) for v in checks.values())
    return {
        "phase": "KF06",
        "increment": "CONT-05-03-02-02",
        "status": "SOURCE_CONFORMANCE_ONLY",
        "checks": {"passed": passed, "failed": len(checks) - passed, "total": len(checks), "results": checks},
        "runtime_gates": {
            "rust_fmt_check_test_clippy_doc": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
            "postgresql_clean_upgrade_rollback_rls_races": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "mysql_clean_upgrade_rollback_innodb_races": "NOT_RUN_ENDPOINT_UNAVAILABLE",
            "host_auth_signal_authorizer_and_housekeeping_loop": "NOT_INTEGRATED",
            "multi_process_timeout_signal_suspension_chaos": "NOT_RUN",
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
