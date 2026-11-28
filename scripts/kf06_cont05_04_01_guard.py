#!/usr/bin/env python3
"""KF06 CONT-05-04-01 source conformance guard; not compiler or live SQL proof."""
from __future__ import annotations

import argparse
import json
import tomllib
from pathlib import Path
from typing import Any


def read(root: Path, rel: str) -> str:
    p = root / rel
    return p.read_text(encoding="utf-8") if p.is_file() else ""


def run_checks(root: Path) -> dict[str, Any]:
    ops = read(root, "crates/platform-services/src/workflows/operator_recovery_ops.rs")
    mod = read(root, "crates/platform-services/src/workflows/mod.rs")
    facade = read(root, "crates/platform-services/src/lib.rs")
    pg = read(root, "crates/adapters/src/database/postgres/workflow_storage/operator_recovery.rs")
    mysql = read(root, "crates/adapters/src/database/mysql/workflow_storage/operator_recovery.rs")
    pg_parent = read(root, "crates/adapters/src/database/postgres/workflow_storage.rs")
    mysql_parent = read(root, "crates/adapters/src/database/mysql/workflow_storage.rs")
    backlog = read(root, "BACKLOG.md")
    design = read(root, "docs/engineering/KF06_CONT05_04_01_GOVERNED_OPERATOR_RECOVERY.md")
    qual = read(root, "docs/engineering/KF06_CONT05_04_01_QUALIFICATION.md")
    runbook = read(root, "docs/runbooks/KF06_OPERATOR_RECOVERY.md")

    name = "20261121000011_kf06_operator_recovery"
    paths = {
        "up": f"database/migrations-pairs/{name}.up.sql",
        "down": f"database/migrations-pairs/{name}.down.sql",
        "mysql_up": f"database/migrations-pairs/{name}.mysql.up.sql",
        "mysql_down": f"database/migrations-pairs/{name}.mysql.down.sql",
    }
    pg_up, pg_down, my_up, my_down = (read(root, paths[k]) for k in ("up", "down", "mysql_up", "mysql_down"))
    try:
        manifest = tomllib.loads(read(root, "database/migrations-pairs/manifest.toml"))
        rows = [x for x in manifest.get("migration", []) if x.get("name") == name]
        manifest_ok = len(rows) == 1 and rows[0] == {"name": name, **{k: Path(v).name for k, v in paths.items()}}
    except (tomllib.TOMLDecodeError, KeyError, TypeError):
        manifest_ok = False

    pg_decide = pg[pg.find("fn decide<'a>"):pg.find("fn expire_due<'a>")]
    my_decide = mysql[mysql.find("fn decide<'a>"):mysql.find("fn expire_due<'a>")]
    checks = {
        "service_and_contract_module_exported": "pub mod operator_recovery_ops;" in mod and "pub use operator_recovery_ops" in mod and "WorkflowOperatorRecoveryService" in mod and "WorkflowOperatorRecoveryService" in facade,
        "authenticated_actor_and_authorizer_required": "AuthenticatedWorkflowActor" in ops and "authorizer: Arc<dyn WorkflowOperatorRecoveryAuthorizer>" in ops and "pub trait WorkflowOperatorRecoveryAuthorizer" in ops,
        "requester_approver_separation_enforced_in_service_and_store": "SelfApproval" in ops and "action.requested_by == principal" in ops and "record.requested_by==command.principal" in pg_decide and "record.requested_by==command.principal" in my_decide,
        "policy_version_pinned_and_reauthorized_on_retry": all(x in ops for x in ["persisted_policy_version: Some(prior.policy_version.clone())", "persisted_policy_version: Some(action.policy_version.clone())", "grant.policy_version != prior.policy_version", "grant.policy_version != action.policy_version"]),
        "quorum_is_bounded_and_dual_control": "MIN_OPERATOR_RECOVERY_APPROVALS: u8 = 2" in ops and "MAX_OPERATOR_RECOVERY_APPROVALS: u8 = 8" in ops and "required_approvals BETWEEN 2 AND 8" in pg_up and "required_approvals BETWEEN 2 AND 8" in my_up,
        "break_glass_is_security_incident_only_and_ttl_is_five_minutes": all(x in ops for x in ["is_break_glass", "SecurityIncidentContainment", "MAX_OPERATOR_RECOVERY_BREAK_GLASS_TTL_MS: u64 = 5 * 60 * 1_000", "self.reason_code.validate_ttl(self.expires_after_ms)"]) and "command.reason_code.validate_ttl(command.expires_after_ms)" in pg and "command.reason_code.validate_ttl(command.expires_after_ms)" in mysql and all(x in design for x in ["only break-glass reason", "capped at five minutes", "does not bypass"]),
        "approver_is_unique_per_action_and_negative_vote_rejects": "UNIQUE (scope_kind,tenant_scope_id,action_id,principal_id)" in pg_up and "uq_kf06_recovery_approval_principal" in my_up and "WorkflowRecoveryActionStatus::Rejected" in pg_decide and "WorkflowRecoveryActionStatus::Rejected" in my_decide,
        "operation_kinds_and_source_states_are_narrow": all(x in ops for x in ["ReleaseQuarantine", "ReplayStep", "MigrateDefinition", "WorkflowState::Quarantined", "WorkflowState::Failed", "WorkflowState::Suspended"]),
        "definition_migration_is_forward_and_same_workflow_scope": "from.scope != *scope" in ops and "to.scope != *scope" in ops and "to.version <= from.version" in ops and "from.workflow_id != to.workflow_id" in ops,
        "replay_safety_requires_projection_or_provider_idempotency": all(x in ops for x in ["DeterministicProjection", "ProviderIdempotent", "provider_idempotency_key", "request_digest"]),
        "evidence_reference_is_opaque_bounded_and_rejects_traversal": all(x in ops for x in ["evidence://", "MAX_OPERATOR_RECOVERY_EVIDENCE_BYTES", "contains(\"..\")", "is_control"]),
        "provider_idempotency_key_is_bounded_and_restricted": all(x in ops for x in ["MAX_PROVIDER_IDEMPOTENCY_KEY_BYTES", "payment key", "../other"]),
        "request_digest_binds_identity_and_request_shape": all(x in ops for x in ["kelson-workflow-operator-recovery-request-v1", "idempotency_id", "expected_run_generation", "requester"]),
        "idempotent_request_retry_reauthorizes_pinned_policy": ops.find("get_by_idempotency") < ops.find("self.authorizer.authorize(") < ops.find("return Ok(prior)"),
        "store_checks_expected_workflow_state_version_generation_under_lock": all(x in pg for x in ["FOR UPDATE", "state != super::state_key(command.expected_state)", "expected_run_generation.get()", "expected_instance_version.get()"]) and all(x in mysql for x in ["FOR UPDATE", "state!=super::state_key(command.expected_state)", "expected_run_generation.get()", "expected_instance_version.get()"]),
        "action_expiry_uses_database_clock_and_bounded_sweeper": all(x in pg for x in ["clock_timestamp()", "expires_at<=clock_timestamp()", "validate_page_size(limit)"]) and all(x in mysql for x in ["UTC_TIMESTAMP(6)", "expires_at<=UTC_TIMESTAMP(6)", "validate_page_size(limit)"]),
        "postgres_and_mysql_adapters_implement_store": "impl WorkflowOperatorRecoveryStore for PgWorkflowStorage" in pg and "impl WorkflowOperatorRecoveryStore for MySqlWorkflowStorage" in mysql,
        "postgres_scope_uses_rls_context_and_mysql_fixed_predicates": "Self::set_tenant_context(&mut tx, scope).await?" in pg and "scope_kind=? AND tenant_scope_id=?" in mysql,
        "decision_lock_order_is_instance_then_action": all(x in pg_decide for x in ["platform_workflow_instances", "FOR UPDATE"]) and pg_decide.find("platform_workflow_instances") < pg_decide.find("fetch_action_tx") and all(x in my_decide for x in ["platform_workflow_instances", "FOR UPDATE"]) and my_decide.find("platform_workflow_instances") < my_decide.find("fetch_action_tx"),
        "postgres_votes_are_unique_and_conflict_fails_closed": "ON CONFLICT DO NOTHING" in pg_decide and "rows_affected()!=1" in pg_decide and "IdempotencyConflict" in pg_decide,
        "mysql_vote_retry_checks_approval_id_and_principal_without_affected_row_assumption": all(x in my_decide for x in ["approval_id=? OR principal_id=?", "stored_approval_id!=command.approval_id.0", "vote.decision_digest!=command.decision_digest", "vote.policy_version!=command.policy_version"]) and "affected_rows" not in my_decide,
        "stale_and_expired_decisions_append_audit": all(x in pg_decide for x in ["WorkflowRecoveryActionStatus::Expired", "WorkflowRecoveryActionStatus::Stale", "append_audit"]) and all(x in my_decide for x in ["WorkflowRecoveryActionStatus::Expired", "WorkflowRecoveryActionStatus::Stale", "append_audit"]),
        "audit_hash_binds_scope_instance_action_and_canonical_payload": all(x in ops for x in ["scope: &'a WorkflowScope", "instance_id: WorkflowInstanceId", "canonicalize_json(payload.clone())", "kelson-workflow-recovery-audit-v1"]),
        "audit_chain_rejects_gaps_tampering_and_mixed_identity": all(x in ops for x in ["expected_sequence", "record.expected_hash()?", "first_identity", "scope != &record.scope", "*instance_id != record.instance_id"]),
        "approval_payload_and_database_timestamp_share_database_derived_time": "to_timestamp($12::double precision/1000.0)" in pg and "db_i64(observed,\"recovery approval time\")" in pg and "DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND)" in mysql and "bind(observed_us)" in mysql,
        "audit_and_approval_records_have_append_only_db_triggers": all(x in pg_up for x in ["ENABLE ROW LEVEL SECURITY", "trg_kf06_recovery_audit_append_only", "trg_kf06_recovery_approvals_append_only", "kf06_reject_workflow_history_update"]) and all(x in my_up for x in ["recovery_audit_no_update", "recovery_audit_no_delete", "recovery_approvals_no_update", "recovery_approvals_no_delete"]),
        "child_foreign_keys_reference_exact_unique_parent_composite": "UNIQUE (scope_kind, tenant_scope_id, instance_id, action_id)" in pg_up and "uq_kf06_recovery_action_instance(scope_kind,tenant_scope_id,instance_id,action_id)" in my_up and "FOREIGN KEY (scope_kind,tenant_scope_id,instance_id,action_id)" in pg_up and "FOREIGN KEY(scope_kind,tenant_scope_id,instance_id,action_id)" in my_up,
        "parent_child_delete_actions_are_restrictive": pg_up.count("ON DELETE RESTRICT") >= 5 and my_up.count("ON DELETE RESTRICT") >= 5,
        "tenant_and_platform_scope_constraints_exist_in_both_dialects": "tenant_scope_id = COALESCE(tenant_id" in pg_up and "tenant_scope_id=tenant_id" in my_up and "scope_kind='P'" in pg_up and "scope_kind='P'" in my_up,
        "migration_manifest_has_one_reversible_v11_pair": manifest_ok and all((root / p).is_file() for p in paths.values()),
        "root_migration_mirrors_match_pair_up_scripts": read(root, "database/migrations/20261121000011_kf06_operator_recovery.sql") == pg_up and read(root, "database/migrations-mysql/20261121000011_kf06_operator_recovery.sql") == my_up,
        "parent_modules_register_adapter_impls": "mod operator_recovery;" in pg_parent and "mod operator_recovery;" in mysql_parent,
        "docs_distinguish_governance_approval_from_action_execution": all(x in design for x in ["does not release quarantine", "replay a step", "mutate workflow state", "Approved` as sufficient authorization"]),
        "runbook_prohibits_manual_bypass_and_requires_full_chain_verification": all(x in runbook for x in ["Do not manually update workflow rows", "sequence 1", "shared database credential", "Do not perform manual repair"]),
        "qualification_and_backlog_record_open_native_live_and_executor_gates": all(x in qual for x in ["NOT_RUN", "NOT_ACCEPTED_BLOCKED", "No recovery executor"]) and "CONT-05-04-01" in backlog and "NOT_ACCEPTED_BLOCKED" in backlog,
    }
    passed = sum(bool(v) for v in checks.values())
    return {
        "phase": "KF06",
        "increment": "CONT-05-04-01",
        "status": "SOURCE_CONFORMANCE_ONLY",
        "checks": {"passed": passed, "failed": len(checks) - passed, "total": len(checks), "results": checks},
        "runtime_gates": {
            "rust_fmt_build_test_clippy": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
            "postgres_clean_install_upgrade_rollback_rls_concurrency": "NOT_RUN_LIVE_ENDPOINT_REQUIRED",
            "mysql_clean_install_upgrade_rollback_concurrency": "NOT_RUN_LIVE_ENDPOINT_REQUIRED",
            "host_identity_and_policy_provider": "NOT_INTEGRATED",
            "governed_recovery_executor": "NOT_IMPLEMENTED_IN_THIS_INCREMENT",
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
