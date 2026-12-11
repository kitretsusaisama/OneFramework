#!/usr/bin/env python3
"""KF06 CONT-05-04-02-02-01 source conformance; not native/runtime proof."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any


def read(root: Path, rel: str) -> str:
    path = root / rel
    return path.read_text(encoding="utf-8") if path.is_file() else ""


def run_checks(root: Path) -> dict[str, Any]:
    handlers = read(root, "crates/platform-services/src/workflows/operator_recovery_handlers.rs")
    execution = read(root, "crates/platform-services/src/workflows/operator_recovery_execution.rs")
    workflow_mod = read(root, "crates/platform-services/src/workflows/mod.rs")
    pg = read(root, "crates/adapters/src/database/postgres/workflow_storage/operator_recovery.rs")
    mysql = read(root, "crates/adapters/src/database/mysql/workflow_storage/operator_recovery.rs")
    pg_commit = read(root, "crates/adapters/src/database/postgres/workflow_storage/operator_recovery/commit.rs")
    mysql_commit = read(root, "crates/adapters/src/database/mysql/workflow_storage/operator_recovery/commit.rs")
    shared_commit = read(root, "crates/adapters/src/database/recovery_commit.rs")
    worker_host = read(root, "examples/eghil-host-worker/src/main.rs")
    pg_parent = read(root, "crates/adapters/src/database/postgres/workflow_storage.rs")
    my_parent = read(root, "crates/adapters/src/database/mysql/workflow_storage.rs")
    backlog = read(root, "BACKLOG.md")
    design = read(root, "docs/engineering/KF06_CONT05_04_02_02_01_OPERATION_HANDLERS.md")
    qualification = read(root, "docs/engineering/KF06_CONT05_04_02_02_01_QUALIFICATION.md")
    runbook = read(root, "docs/runbooks/KF06_RECOVERY_OPERATION_HANDLERS.md")

    source_store_pg = pg[pg.find("impl WorkflowRecoverySourceStore for PgWorkflowStorage"):]
    source_store_mysql = mysql[mysql.find("impl WorkflowRecoverySourceStore for MySqlWorkflowStorage"):]
    commit_contract = handlers[handlers.find("pub trait WorkflowRecoveryOperationCommitStore"):handlers.find("#[derive(Clone, Debug, PartialEq)]\npub enum WorkflowRecoveryOperationRunOutcome")]
    executor = handlers[handlers.find("pub struct WorkflowRecoveryOperationExecutor"):handlers.find("fn validate_source_attempt")]

    checks = {
        "handler_module_is_public_and_types_are_exported": (
            "pub mod operator_recovery_handlers;" in workflow_mod
            and "pub use operator_recovery_handlers" in workflow_mod
            and all(name in workflow_mod for name in [
                "WorkflowRecoveryOperationExecutor", "WorkflowRecoveryOperationCommitStore",
                "WorkflowRecoverySourceStore", "WorkflowRecoveryProviderReplayGateway",
            ])
        ),
        "execution_service_reauthorizes_existing_claim": (
            "pub async fn authorize_existing" in execution
            and "self.load_and_authorize(actor, execution).await" in execution
            and ".authorize_existing(actor, &execution)" in executor
        ),
        "registry_keys_bind_exact_definition_digest_and_handler": (
            "struct ProjectionBindingKey" in handlers
            and "definition: DefinitionReference" in handlers
            and "struct MigrationBindingKey" in handlers
            and "from: DefinitionReference" in handlers and "to: DefinitionReference" in handlers
            and "handler_key: HandlerKey" in handlers
            and "registry.contains_key(&key)" in handlers
            and "AlreadyRegistered" in handlers
        ),
        "migration_binding_is_forward_same_scope_same_workflow": all(value in handlers for value in [
            "from.scope != to.scope", "from.workflow_id != to.workflow_id", "to.version <= from.version"
        ]),
        "handler_results_are_payload_bounded_and_digest_checked": all(value in handlers for value in [
            "WorkflowRecoveryProjectionResult", "validate_payload(&self.output, MAX_WORKFLOW_PAYLOAD_BYTES)",
            "EffectRequestDigest::for_payload(&self.output)", "WorkflowRecoveryHandlerError::DigestMismatch"
        ]),
        "migration_proof_payloads_are_hashed_against_approved_digests": all(value in handlers for value in [
            "mapping_proof: serde_json::Value", "dry_run_proof: serde_json::Value",
            "EffectRequestDigest::for_payload(&self.mapping_proof)",
            "EffectRequestDigest::for_payload(&self.dry_run_proof)",
            "EffectRequestDigest::for_payload(&self.input)", "EffectRequestDigest::for_payload(&self.output)",
            "proof_input != Some(expected_input.as_str())", "proof_output != Some(expected_output.as_str())",
            "&actual_mapping != expected_mapping", "&actual_dry_run != expected_dry_run"
        ]),
        "definition_manifest_digest_is_recomputed": (
            ".reference(reference.scope.clone())" in handlers
            and "computed_reference != *reference" in handlers
        ),
        "source_reads_are_scope_instance_and_record_bound": all(value in handlers for value in [
            "trait WorkflowRecoverySourceStore", "scope: &'a WorkflowScope",
            "instance_id: WorkflowInstanceId", "event_id: Uuid", "attempt_id: AttemptId"
        ]),
        "postgres_event_source_read_uses_all_scope_keys": all(value in source_store_pg for value in [
            "impl WorkflowRecoverySourceStore for PgWorkflowStorage", "platform_workflow_events",
            "scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND event_id=$4",
            "event.scope != *scope", "event.instance_id != instance_id", "event.event_id != event_id"
        ]),
        "postgres_attempt_source_read_uses_all_scope_keys": all(value in source_store_pg for value in [
            "platform_workflow_step_attempts", "scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND attempt_id=$4",
            "attempt.intent.scope != *scope", "attempt.intent.instance_id != instance_id",
            "attempt.intent.attempt_id != attempt_id", "attempt.intent.validate()"
        ]),
        "mysql_event_source_read_uses_all_scope_keys": all(value in source_store_mysql for value in [
            "impl WorkflowRecoverySourceStore for MySqlWorkflowStorage", "platform_workflow_events",
            "scope_kind=? AND tenant_scope_id=? AND instance_id=? AND event_id=?",
            "event.scope != *scope", "event.instance_id != instance_id", "event.event_id != event_id"
        ]),
        "mysql_attempt_source_read_uses_all_scope_keys": all(value in source_store_mysql for value in [
            "platform_workflow_step_attempts", "scope_kind=? AND tenant_scope_id=? AND instance_id=? AND attempt_id=?",
            "attempt.intent.scope != *scope", "attempt.intent.instance_id != instance_id",
            "attempt.intent.attempt_id != attempt_id", "attempt.intent.validate()"
        ]),
        "mysql_source_reader_uses_explicit_scope_without_nonexistent_rls_helper": (
            "MySqlWorkflowStorage::set_tenant_context" not in source_store_mysql
            and "self.columns(scope)?" in source_store_mysql
        ),
        "quarantine_release_requires_indeterminate_exact_attempt_and_effect": all(value in executor for value in [
            "StepAttemptState::Indeterminate", "validate_source_attempt(", ".verify(context.clone(), attempt, *resolution)",
            "proof.attempt_id != *target_attempt_id", "proof.effect_id != *effect_id",
            "&proof.request_digest != request_digest"
        ]),
        "provider_replay_reuses_exact_effect_digest_and_idempotency_key": all(value in handlers for value in [
            "provider_idempotency_key: ProviderIdempotencyKey", "provider_idempotency_key.clone()",
            "request_digest: request_digest.clone()", "effect_id: *effect_id",
            "RetryableNotAccepted", "PermanentNotAccepted", "Indeterminate"
        ]),
        "provider_uncertainty_is_not_misreported_as_success": (
            "WorkflowRecoveryProviderReplayOutcome::Indeterminate" in executor
            and "WorkflowRecoveryExecutionOutcome::Indeterminate" in executor
            and "RetryableNotAccepted" in executor
        ),
        "stable_resource_fence_ids_are_separate_by_resource_type": all(value in handlers for value in [
            "QuarantinedAttempt(AttemptId)", "ReplayedStep(StepId)", "WorkflowDefinition",
            "operator-recovery/resource/quarantine/", "operator-recovery/resource/replay/",
            "operator-recovery/resource/definition/"
        ]),
        "prepared_mutations_reject_wrong_target_state_and_bad_evidence": all(value in handlers for value in [
            "RecoveryEvidenceReference::parse(evidence_reference.as_str().to_owned())",
            "WorkflowRecoveryTargetState::Fail", "WorkflowRecoveryTargetState::Resume",
            "WorkflowRecoveryHandlerError::OperationResultMismatch"
        ]),
        "commit_command_binds_actor_event_and_stable_outbox_identity": all(value in handlers for value in [
            "self.actor != self.execution.worker_principal", "self.event_type.as_str() != expected_event_type",
            "self.event_payload != expected_event_payload", "fn event_suffix(&self)",
            "workflow-recovery:{}:{}", "self.outbox_idempotency_key != expected_outbox_key"
        ]),
        "atomic_commit_contract_requires_domain_event_outbox_audit_and_terminalization": all(value in commit_contract for value in [
            "resource-specific KF05 authority row", "mutate domain state", "append workflow event",
            "insert KF04 outbox intent", "append the hash-chained recovery audit",
            "terminalize current execution + attempt-history rows", "All rows commit or none do"
        ]),
        "atomic_commit_lock_order_separates_execution_and_resource_fences": (
            "execution KF05 authority row -> resource-specific KF05 authority row" in commit_contract
            and "execution KF05 authority → resource-specific KF05 authority" in design
        ),
        "operation_handlers_do_not_receive_sql_transaction": (
            "No handler is permitted to receive a SQL transaction" in handlers
            and "WorkflowPortFuture<'a, WorkflowRecoveryOperationCommitReceipt>" in commit_contract
        ),
        "postgres_mysql_atomic_commit_adapters_and_uncertain_ack_receipts_exist": (
            "impl WorkflowRecoveryOperationCommitStore for PgWorkflowStorage" in pg_commit
            and "impl WorkflowRecoveryOperationCommitStore for MySqlWorkflowStorage" in mysql_commit
            and "command_digest(&command)" in pg_commit and "command_digest(&command)" in mysql_commit
            and "append_audit" in pg_commit and "append_audit" in mysql_commit
            and "platform_outbox" in pg_commit and "platform_outbox" in mysql_commit
            and "resource-specific" in commit_contract
            and "get_receipt" in handlers and "reconcile_commit_receipt" in executor
            and "pub(crate) fn command_digest" in shared_commit
        ),
        "worker_host_exposes_all_recovery_storage_ports": all(value in worker_host for value in [
            "workflow.recovery.governance_store", "workflow.recovery.execution_store",
            "workflow.recovery.source_store", "workflow.recovery.commit_store",
        ]),
        "source_candidate_and_runtime_gates_are_explicit": all(value in design for value in [
            "NOT_ACCEPTED_BLOCKED", "resource-specific KF05 fence",
        ]) and all(value in qualification for value in [
            "NOT_ACCEPTED_BLOCKED", "Rust compilation", "live PostgreSQL", "live MySQL",
            "WorkflowRecoveryOperationCommitStore", "NOT_RUN"
        ]),
        "backlog_tracks_recovery_handlers_and_kf13_commit_adapter_closure": all(value in backlog for value in [
            "CONT-05-04-02-02-01", "WorkflowRecoveryOperationCommitStore",
            "KF13.01", "NOT_ACCEPTED_BLOCKED"
        ]),
        "runbook_rejects_approval_only_execution_and_unfenced_writes": all(value in runbook for value in [
            "Approved is not execution authority", "resource-specific KF05 fence",
            "Never commit", "provider idempotency key"
        ]),
    }
    passed = sum(bool(v) for v in checks.values())
    return {
        "phase": "KF06",
        "increment": "CONT-05-04-02-02-01+02",
        "status": "SOURCE_CONFORMANCE_ONLY",
        "checks": {"passed": passed, "failed": len(checks) - passed, "total": len(checks), "results": checks},
        "runtime_gates": {
            "rustfmt_compile_unit_doc_clippy": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
            "postgres_live_source_reads_and_atomic_commit": "NOT_RUN_LIVE_ENDPOINT_REQUIRED",
            "mysql_live_source_reads_and_atomic_commit": "NOT_RUN_LIVE_ENDPOINT_REQUIRED",
            "postgres_mysql_atomic_commit_store_adapters": "IMPLEMENTED_SOURCE_NOT_RUN",
            "host_recovery_store_port_registration": "WIRED_APPLICATION_EXECUTOR_AND_AUTHORITY_BINDING_REQUIRED",
            "host_supervised_execution_heartbeat_and_cancellation": "NOT_INTEGRATED",
            "provider_adapter_idempotency_and_lost_ack": "CONTRACT_ONLY_ADAPTER_NOT_INTEGRATED",
            "multi_process_chaos_and_failover": "NOT_RUN",
            "measured_performance_and_slos": "NOT_RUN",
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
