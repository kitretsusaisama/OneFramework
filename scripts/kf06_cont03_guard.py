#!/usr/bin/env python3
"""KF06 CONT-03 source checks. These are not native SQL/runtime proof."""
from __future__ import annotations
import argparse, json
from pathlib import Path
from typing import Any

TABLES = [
    "platform_workflow_definitions", "platform_workflow_instances", "platform_workflow_events",
    "platform_workflow_wakeups", "platform_workflow_execution_leases", "platform_workflow_step_attempts",
    "platform_workflow_checkpoints", "platform_workflow_compensations", "platform_workflow_approval_gates",
    "platform_workflow_approvals", "platform_workflow_timers",
]

def read(root: Path, rel: str) -> str:
    path=root/rel
    return path.read_text(encoding="utf-8") if path.is_file() else ""

def run_checks(root: Path) -> dict[str, Any]:
    pg=read(root,"database/migrations/20261121000006_kf06_workflow_runtime.sql")
    my=read(root,"database/migrations-mysql/20261121000006_kf06_workflow_runtime.sql")
    pg_down=read(root,"database/migrations-pairs/20261121000006_kf06_workflow_runtime.down.sql")
    my_down=read(root,"database/migrations-pairs/20261121000006_kf06_workflow_runtime.mysql.down.sql")
    pg_adapter=read(root,"crates/adapters/src/database/postgres/workflow_storage.rs")
    my_adapter=read(root,"crates/adapters/src/database/mysql/workflow_storage.rs")
    scope=read(root,"crates/adapters/src/database/workflow_scope.rs")
    pg_mod=read(root,"crates/adapters/src/database/postgres/mod.rs")
    my_mod=read(root,"crates/adapters/src/database/mysql/mod.rs")
    root_mod=read(root,"crates/adapters/src/lib.rs")
    manifest=read(root,"database/migrations-pairs/manifest.toml")
    backlog=read(root,"BACKLOG.md")
    checks={
        "postgres_migration_has_all_workflow_ledgers": all(f"CREATE TABLE {t}" in pg for t in TABLES),
        "mysql_migration_has_all_workflow_ledgers": all(f"CREATE TABLE {t}" in my for t in TABLES),
        "pg_definition_versions_are_scope_qualified_and_immutable": "PRIMARY KEY (scope_kind, tenant_scope_id, workflow_id, definition_version)" in pg and "definition_digest" in pg,
        "mysql_definition_versions_are_scope_qualified": "PRIMARY KEY(scope_kind, tenant_scope_id, workflow_id, definition_version)" in my,
        "workflow_instance_uses_optimistic_version_and_run_generation": "instance_version bigint NOT NULL CHECK (instance_version > 0)" in pg and "run_generation bigint NOT NULL CHECK (run_generation > 0)" in pg,
        "workflow_events_are_append_only_sequenced_and_idempotent": "PRIMARY KEY (scope_kind, tenant_scope_id, instance_id, event_sequence)" in pg and "UNIQUE (scope_kind, tenant_scope_id, event_id)" in pg,
        "workflow_wakeups_have_durable_due_index": "ix_kf06_workflow_wakeups_due" in pg and "ix_kf06_workflow_wakeups_due" in my,
        "workflow_leases_have_monotonic_fences_and_expiry": "fence_generation bigint NOT NULL DEFAULT 0" in pg and "lease_expires_at timestamptz" in pg and "fence_generation BIGINT NOT NULL DEFAULT 0" in my,
        "attempt_effect_id_allows_distinct_retry_attempts": "UNIQUE (scope_kind, tenant_scope_id, effect_id, attempt_number)" in pg and "uq_kf06_step_effect_attempt(scope_kind, tenant_scope_id, effect_id, attempt_number)" in my,
        "attempts_bind_request_digest": "request_digest char(64) NOT NULL" in pg and "request_digest CHAR(64)" in my,
        "checkpoints_have_output_digest_and_full_record": "output_sha256 char(64) NOT NULL" in pg and "record_payload jsonb NOT NULL" in pg and "record_payload JSON NOT NULL" in my,
        "compensation_ledger_has_reverse_order_index": "ix_kf06_compensation_pending" in pg and "ix_kf06_compensation_pending" in my,
        "approval_gate_stores_dual_control_policy": "dual_control boolean NOT NULL" in pg and "dual_control BOOLEAN NOT NULL" in my,
        "timers_have_database_claim_lease_fields": "lease_expires_at timestamptz NULL" in pg and "lease_expires_at DATETIME(6) NULL" in my,
        "fired_timer_persists_completion_event_identity": "fired_event_id uuid NULL" in pg and "fired_event_id BINARY(16) NULL" in my and "ck_kf06_timer_fired_event" in my,
        "postgres_rls_enabled_on_all_ledgers": "ALTER TABLE %I ENABLE ROW LEVEL SECURITY" in pg and all(t in pg for t in TABLES),
        "postgres_rls_fails_closed_to_tenant_or_platform_role": "tenant_id = kelson_current_tenant() OR current_user = ''kelson_platform''" in pg,
        "postgres_immutable_history_is_guarded_by_triggers_and_runtime_grants": all(x in pg for x in ["trg_kf06_workflow_definitions_immutable", "trg_kf06_workflow_events_append_only", "REVOKE UPDATE, DELETE", "GRANT SELECT, INSERT"]),
        "mysql_immutable_history_is_guarded_by_update_delete_triggers": all(x in my for x in ["trg_kf06_workflow_definitions_no_update", "trg_kf06_workflow_definitions_no_delete", "trg_kf06_workflow_events_no_update", "trg_kf06_workflow_events_no_delete"]),
        "mysql_explicitly_documents_no_rls": "MySQL has no native RLS" in my,
        "mysql_has_binary_uuid_and_innodb": "BINARY(16)" in my and "ENGINE=InnoDB" in my,
        "postgres_and_mysql_down_migrations_cover_ledgers": all(t in pg_down for t in TABLES) and all(f"DROP TABLE IF EXISTS {t}" in my_down for t in reversed(TABLES)),
        "history_triggers_are_removed_by_down_migrations": all(x in pg_down for x in ["DROP TRIGGER IF EXISTS trg_kf06_workflow_events_append_only", "DROP FUNCTION IF EXISTS kf06_reject_workflow_history_update"]) and all(x in my_down for x in ["DROP TRIGGER IF EXISTS trg_kf06_workflow_definitions_no_update", "DROP TRIGGER IF EXISTS trg_kf06_workflow_events_no_delete"]),
        "migration_pair_is_registered": "20261121000006_kf06_workflow_runtime" in manifest and "mysql_up =" in manifest,
        "adapter_scope_rejects_nil_and_cross_tenant": all(x in scope for x in ["new_tenant", "tenant_id.is_nil()", "WorkflowPortError::ScopeMismatch"]),
        "platform_and_tenant_namespaces_are_distinct": "kind: \"P\"" in scope and "kind: \"T\"" in scope and "tenant_scope_id" in scope,
        "postgres_adapter_is_exported": "pub mod workflow_storage;" in pg_mod and "PgWorkflowStorage" in pg_mod and "PgWorkflowStorage" in root_mod,
        "mysql_adapter_is_exported": "pub mod workflow_storage;" in my_mod and "MySqlWorkflowStorage" in my_mod and "MySqlWorkflowStorage" in root_mod,
        "definition_registry_enforces_immutable_digest": "impl WorkflowDefinitionRegistry for PgWorkflowStorage" in pg_adapter and "DefinitionVersionConflict" in pg_adapter and "impl WorkflowDefinitionRegistry for MySqlWorkflowStorage" in my_adapter,
        "mysql_definition_replay_does_not_fire_immutable_update_trigger": "ON DUPLICATE KEY UPDATE" not in my_adapter and "db.is_unique_violation()" in my_adapter,
        "instance_creation_commits_first_event_and_wakeup": "impl WorkflowRepository for PgWorkflowStorage" in pg_adapter and "Self::insert_event(&mut tx, cols, &event)" in pg_adapter and "Self::insert_wakeup" in pg_adapter,
        "transition_uses_row_lock_and_optimistic_version": "FOR UPDATE" in pg_adapter and "instance_version=$8" in pg_adapter and "FOR UPDATE" in my_adapter,
        "leases_use_database_clock_and_exact_fencing": "lease_expires_at > clock_timestamp()" in pg_adapter and "fence_generation=$7" in pg_adapter and "lease_expires_at>UTC_TIMESTAMP(6)" in my_adapter,
        "lease_ttl_is_validated_by_contract": "validate_lease_ttl(ttl_ms)?" in pg_adapter and "validate_lease_ttl(ttl_ms)?" in my_adapter,
        "step_intent_is_digest_bound_and_idempotent": "intent.validate()" in pg_adapter and "request_digest<>$4" in pg_adapter and "request_digest<>?" in my_adapter,
        "step_completion_atomically_persists_checkpoint_event_and_wakeup": all(x in pg_adapter for x in ["fn commit_step_completion", "platform_workflow_checkpoints", "Self::insert_event", "Self::insert_wakeup", "verify_execution_lease"]),
        "step_completion_implemented_for_both_engines": "fn commit_step_completion" in pg_adapter and "fn commit_step_completion" in my_adapter and "not implemented in this source increment" not in pg_adapter and "not implemented in this source increment" not in my_adapter,
        "compensation_plan_is_atomic_with_state_and_event": all(x in pg_adapter for x in ["fn begin_compensation", "platform_workflow_compensations", "WorkflowState::Compensating", "Self::insert_event"]),
        "compensation_outcome_is_fenced_and_event_atomic": "impl CompensationStore for PgWorkflowStorage" in pg_adapter and "impl CompensationStore for MySqlWorkflowStorage" in my_adapter and "verify_execution_lease" in pg_adapter and "verify_execution_lease" in my_adapter,
        "approval_decisions_implemented_for_both_engines": "impl ApprovalStore for PgWorkflowStorage" in pg_adapter and "impl ApprovalStore for MySqlWorkflowStorage" in my_adapter,
        "approval_decisions_are_idempotent_and_identity_bound": "prior_record.decision != *decision" in pg_adapter and "prior_record.decision != *decision" in my_adapter and "IdempotencyConflict" in pg_adapter and "IdempotencyConflict" in my_adapter,
        "approval_tally_uses_persisted_policy_and_distinct_principal": all(x in pg_adapter for x in ["required_approvals", "require_distinct_approvers", "approved_count >= i64::from(required)", "command.next_state != next_state"]) and all(x in my_adapter for x in ["required_approvals", "require_distinct_approvers", "approved_count >= i64::from(required)", "command.next_state != next_state"]),
        "approval_decision_event_and_wakeup_are_atomic": all(x in pg_adapter for x in ["impl ApprovalStore", "platform_workflow_approvals", "Self::insert_event", "Self::insert_wakeup"]) and all(x in my_adapter for x in ["impl ApprovalStore", "platform_workflow_approvals", "Self::insert_event", "Self::insert_wakeup"]),
        "approval_replay_is_checked_before_optimistic_version": pg_adapter.index("let prior: Option<serde_json::Value>") < pg_adapter.index("if instance.version != command.expected_instance_version") and my_adapter.index("let prior: Option<serde_json::Value>") < my_adapter.index("if instance.version != command.expected_instance_version"),
        "timer_claims_use_db_clock_skip_locked_and_monotonic_fences": all(x in pg_adapter for x in ["impl TimerStore", "FOR UPDATE SKIP LOCKED", "due_at<=clock_timestamp()", "fence_generation", "lease_expires_at=clock_timestamp()"] ) and all(x in my_adapter for x in ["impl TimerStore", "FOR UPDATE SKIP LOCKED", "due_at<=UTC_TIMESTAMP(6)", "fence_generation", "DATE_ADD(UTC_TIMESTAMP(6)"]),
        "timer_renewal_requires_exact_unexpired_claim": all(x in pg_adapter for x in ["fn renew_claim", "lease_id=$5", "fence_generation=$7", "lease_expires_at>clock_timestamp()", "LeaseLost"]) and all(x in my_adapter for x in ["fn renew_claim", "lease_id=?", "fence_generation=?", "lease_expires_at>UTC_TIMESTAMP(6)", "LeaseLost"]),
        "timer_completion_is_fenced_and_event_wakeup_atomic": all(x in pg_adapter for x in ["fn complete_claim", "status='fired'", "fired_event_id=$1", "lease_expires_at>clock_timestamp()", "Self::insert_event", "Self::insert_wakeup"]) and all(x in my_adapter for x in ["fn complete_claim", "status='fired'", "fired_event_id=?", "lease_expires_at>UTC_TIMESTAMP(6)", "Self::insert_event", "Self::insert_wakeup"]),
        "timer_completion_retry_after_commit_uncertainty_is_idempotent": all(x in pg_adapter for x in ['timer_status == "fired"', "fired_event_id == Some(completion.event_id)", "IdempotencyConflict"]) and all(x in my_adapter for x in ['timer_status=="fired"', "fired_event_id==Some(completion.event_id)", "IdempotencyConflict"]),
        "timer_cancel_is_idempotent_but_cannot_cancel_fired_timer": all(x in pg_adapter for x in ["fn cancel", 'Some("cancelled")', 'Some("fired")']) and all(x in my_adapter for x in ["fn cancel", 'Some("cancelled")', 'Some("fired")']),
        "stale_or_terminal_run_timers_are_retired_before_claim": all(x in pg_adapter for x in ["i.run_generation<>t.run_generation", "i.state IN ('completed','failed','cancelled','quarantined','suspended')", "i.deadline_at<=clock_timestamp()"]) and all(x in my_adapter for x in ["i.run_generation<>t.run_generation", "i.state IN ('completed','failed','cancelled','quarantined','suspended')", "i.deadline_at<=UTC_TIMESTAMP(6)"]),
        "timer_completion_checks_instance_scope_and_run_generation": all(x in pg_adapter for x in ["instance.scope != claim.timer.scope", "instance.run_generation != claim.timer.generation"]) and all(x in my_adapter for x in ["instance.scope!=claim.timer.scope", "instance.run_generation!=claim.timer.generation"]),
        "checkpoint_reads_follow_manifest_ordinal": "jsonb_array_elements(d.manifest->'steps')" in pg_adapter and "JSON_TABLE(d.manifest" in my_adapter,
        "event_reads_are_sequence_bounded": "event_sequence>$4 ORDER BY event_sequence ASC LIMIT $5" in pg_adapter and "event_sequence>? ORDER BY event_sequence ASC LIMIT ?" in my_adapter,
        "shared_scope_unit_tests_cover_cross_tenant_and_nil": "tenant_adapter_is_fixed_and_rejects_cross_tenant_or_platform_scope" in scope and "nil_tenant_is_rejected" in scope,
        "backlog_marks_cont03_source_complete_but_runtime_gates_open": "### CONT-03 — PostgreSQL/MySQL durable persistence" in backlog and "Implement approval decisions on both engines" in backlog and "Implement database-clock timer claim/renew/complete/cancel" in backlog and "[ ] Add reusable cross-adapter conformance fixtures" in backlog,
    }
    passed=sum(checks.values())
    return {"phase":"KF06","increment":"CONT-03","status":"SOURCE_CONFORMANCE_ONLY","checks":{"passed":passed,"failed":len(checks)-passed,"total":len(checks),"results":checks},"runtime_gates":{"rust_build":"NOT_RUN_TOOLCHAIN_UNAVAILABLE","postgresql":"NOT_RUN_ENDPOINT_UNAVAILABLE","mysql":"NOT_RUN_ENDPOINT_UNAVAILABLE"}}

def main()->int:
    p=argparse.ArgumentParser();p.add_argument("--root",type=Path,default=Path(__file__).resolve().parents[1]);p.add_argument("--output",type=Path);args=p.parse_args()
    result=run_checks(args.root);text=json.dumps(result,indent=2,sort_keys=True)
    if args.output:args.output.parent.mkdir(parents=True,exist_ok=True);args.output.write_text(text+"\n",encoding="utf-8")
    print(text);return 0 if result["checks"]["failed"]==0 else 1
if __name__=="__main__":raise SystemExit(main())
