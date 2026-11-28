#!/usr/bin/env python3
"""Source conformance checks for KF06 CONT-02; not Rust/runtime proof."""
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
    registry = read(root, "crates/platform-services/src/workflows/definition_registry.rs")
    module = read(root, "crates/platform-services/src/workflows/mod.rs")
    manifest = read(root, "crates/platform-services/Cargo.toml")
    tests = read(root, "crates/platform-services/src/workflows/contracts.rs") + read(
        root, "crates/platform-services/src/workflows/definition_registry.rs"
    )
    docs = read(root, "docs/engineering/KF06_CONT02_CANONICAL_CONTRACTS.md")
    backlog = read(root, "BACKLOG.md")
    acceptance = {}
    try:
        acceptance = json.loads(read(root, "conformance/kf06/acceptance-contract.json"))
    except json.JSONDecodeError:
        pass

    checks = {
        "stable_workflow_step_and_handler_ids": all(token in contracts for token in ["WorkflowId", "StepId", "HandlerKey"]),
        "tenant_principal_ids_reuse_kernel_types": "kernel::identity::{CorrelationId, PrincipalId, TenantId}" in contracts,
        "definition_version_is_nonzero_and_serde_validated": "pub struct DefinitionVersion(u64)" in contracts and "serde(try_from = \"u64\", into = \"u64\")" in contracts,
        "digest_is_validated_sha256_hex": "pub struct DefinitionDigest(String)" in contracts and "Sha256::digest" in contracts,
        "logical_run_and_fence_generations_are_distinct": "pub struct RunGeneration(u64)" in contracts and "pub struct FenceGeneration(u64)" in contracts,
        "attempt_and_instance_identity_typed": "pub struct AttemptId(pub Uuid)" in contracts and "pub struct WorkflowInstanceId(pub Uuid)" in contracts,
        "outcome_certainty_is_explicit": all(token in contracts for token in ["NotAccepted", "Accepted", "Indeterminate"]),
        "definition_manifest_has_canonicalization_version": "canonicalization_version: u16" in contracts and "self.canonicalization_version != 1" in contracts,
        "manifest_canonicalizes_nested_json_object_keys": "fn canonicalize_json" in contracts and "BTreeMap" in contracts,
        "manifest_digest_hashes_canonical_bytes": "Sha256::digest(self.canonical_bytes()?)" in contracts,
        "manifest_bounds_steps_retries_time_and_fanout": all(token in contracts for token in ["MAX_STEPS_PER_WORKFLOW", "MAX_RETRY_ATTEMPTS", "MAX_STEP_TIMEOUT_MS", "MAX_STEP_FAN_OUT"]),
        "manifest_validates_stable_step_ids_and_ordinals": "DuplicateStepId" in contracts and "InvalidStepOrder" in contracts,
        "manifest_validates_dependencies_and_cycles": all(token in contracts for token in ["UnknownDependency", "InvalidDependency", "DependencyCycle"]),
        "payload_event_manifest_and_page_limits_exist": all(token in contracts for token in ["MAX_WORKFLOW_PAYLOAD_BYTES", "MAX_EVENT_PAYLOAD_BYTES", "MAX_MANIFEST_BYTES", "MAX_EVENT_PAGE_SIZE"]),
        "lease_ttl_is_bounded": "MIN_LEASE_TTL_MS" in contracts and "MAX_LEASE_TTL_MS" in contracts and "validate_lease_ttl" in contracts,
        "workflow_definition_registry_port_exists": "pub trait WorkflowDefinitionRegistry" in contracts,
        "workflow_repository_port_exists": "pub trait WorkflowRepository" in contracts,
        "execution_lease_port_exists": "pub trait WorkflowExecutionLeaseStore" in contracts,
        "step_attempt_and_checkpoint_ports_exist": "pub trait StepAttemptStore" in contracts and "pub trait WorkflowCheckpointStore" in contracts,
        "compensation_approval_timer_event_ports_exist": all(token in contracts for token in ["pub trait CompensationStore", "pub trait ApprovalStore", "pub trait TimerStore", "pub trait WorkflowEventStore"]),
        "repository_exposes_atomic_step_completion": "fn commit_step_completion" in contracts and "atomically finalize the attempt" in contracts,
        "transition_is_optimistic_and_event_atomic": "expected_version: InstanceVersion" in contracts and "transition commits append event/outbox rows" in contracts and "same database transaction" in contracts,
        "lease_contract_requires_exact_lease_and_fence": all(token in contracts for token in ["lease_id", "fence_generation", "database time"]),
        "effect_identity_is_uuid_v5_and_domain_separated": "Uuid::new_v5" in contracts and "kelson-workflow-effect-v1" in contracts,
        "effect_identity_uses_scope_run_step_and_slot": all(token in contracts for token in ["scope: &'a WorkflowScope", "generation: u64", "step_id: &'a StepId", "effect_slot: &'a str"]),
        "step_and_compensation_intents_bind_request_digest": "pub struct EffectRequestDigest(String)" in contracts and contracts.count("request_digest: EffectRequestDigest") >= 2,
        "request_digest_rejects_noncanonical_sha256": "effect_request_digest_is_strict_sha256_hex" in tests and "step_attempt_intent_digest_must_match_normalized_input" in tests and "pub fn for_payload" in contracts and "self.request_digest != EffectRequestDigest::for_payload(&self.input)?" in contracts,
        "attempt_uuid_is_excluded_from_effect_identity": "Attempt UUID and attempt number are intentionally excluded" in docs,
        "registry_is_scoped_by_workflow_version": all(token in registry for token in ["scope: WorkflowScope", "workflow_id", "version"]),
        "registry_rejects_immutable_version_replacement": "WorkflowPortError::DefinitionVersionConflict" in registry,
        "registry_requires_exact_digest_for_lookup": "stored_reference == reference" in registry,
        "in_memory_registry_is_not_called_durable": "process-local" in registry and "not an implementation of the durable CONT-03" in registry and "registry. CONT-03 supplies" in registry,
        "registry_tests_idempotency_and_version_conflict": "same_immutable_version_is_idempotent_but_changed_content_is_rejected" in tests,
        "registry_tests_scope_separation_and_exact_digest": "same_definition_version_isolated_by_scope" in tests and "definition_lookup_requires_exact_digest" in tests,
        "contracts_test_nonzero_serde_and_retry_identity": "serde_cannot_construct_zero_definition_or_generation_values" in tests and "attempt_identity_is_stable_across_retries_but_scoped_and_generation_bound" in tests,
        "contracts_test_certainty_bounds_and_digest": all(token in tests for token in ["completion_rejects_uncertain_success", "lease_and_page_bounds_are_explicit", "canonical_definition_digest_is_stable_and_content_sensitive"]),
        "contracts_test_event_correlation_and_terminal_matrix": "wakeup_must_reference_the_same_event_and_instance_scope" in tests and "indeterminate_completion_must_quarantine_the_workflow" in tests and "state_machine_terminal_states_have_no_exit_edges" in tests,
        "sha2_workspace_dependency_declared": "sha2 = { workspace = true }" in manifest,
        "public_workflow_module_exports_contracts": "pub mod contracts;" in module and "pub mod definition_registry;" in module,
        "docs_explain_closure_hashing_limit_and_non_exactly_once": "never a Rust function pointer" in docs and "does not by itself provide exactly-once" in docs,
        "docs_define_canonicalization_and_all_bounds": "canonicalization_version = 1" in docs and "Explicit bounds" in docs,
        "docs_define_all_durable_ports_and_adapter_rules": all(token in docs for token in ["WorkflowRepository", "WorkflowExecutionLeaseStore", "WorkflowEventStore", "database time"]),
        "backlog_marks_cont02_source_items_complete": "**CONT-02 status:** source contract and reference registry candidate implemented" in backlog and "- [x] Define typed stable workflow IDs" in backlog,
        "tenant_scope_rejects_nil_identity": "pub fn validate(&self) -> Result<(), WorkflowContractError>" in contracts and "Self::Tenant(_) => Err(WorkflowContractError::InvalidScope)" in contracts,
        "write_commands_validate_scope_and_uuid_identity": all(token in contracts for token in ["self.scope.validate()?", "self.idempotency_id.is_nil()", "self.attempt_id.0.is_nil()", "self.lease_id.is_nil()"]),
        "approval_gate_requires_dual_control_policy": "self.dual_control && (self.required_approvals < 2 || !self.require_distinct_approvers)" in contracts,
        "timers_validate_scope_identity_and_claim": all(token in contracts for token in ["impl WorkflowTimer", "impl WorkflowTimerClaim", "fn complete_claim", "fn renew_claim"]),
        "compensation_plan_is_atomic_and_effect_ids_unique": "fn begin_compensation" in contracts and "effect_ids.insert(item.effect_id)" in contracts and "persist the complete bounded plan" in contracts,
        "step_outcome_classes_restrict_next_state": "outcome_target_is_valid" in contracts and "StepAttemptState::PermanentFailure => matches!" in contracts,
        "compensation_plan_reverse_ordinals_are_contiguous": "item.reverse_ordinal as usize != index" in contracts,
        "approval_decision_and_transition_are_one_atomic_contract": all(token in contracts for token in ["pub struct ApprovalDecisionCommit", "pub struct ApprovalDecisionCommitResult", "gate tally/resolution, instance transition, event and wake-up in one database transaction", "fn decide<'a>(&'a self, command: ApprovalDecisionCommit)"]),
        "compensation_outcome_event_wakeup_are_atomic": all(token in contracts for token in ["pub event_id: Uuid", "pub event_payload: serde_json::Value", "pub wakeup: Option<WorkflowWakeup>", "Commits outcome, append-only event and optional wake-up atomically"]),
        "public_module_reexports_approval_compensation_timer_commands": all(token in module for token in ["ApprovalGateIntent", "BeginCompensationCommit", "TimerClaimCompletion"]),
        "acceptance_records_cont02_without_production_claim": acceptance.get("status") == "IN_PROGRESS_SOURCE_CANDIDATE_NOT_ACCEPTED" and acceptance.get("increment_status", {}).get("CONT-02", {}).get("native_rust") == "NOT_RUN",
    }
    passed = sum(1 for ok in checks.values() if ok)
    return {
        "contract_id": "KF06-CONT-02-SOURCE-CONFORMANCE-v1",
        "phase": "KF-06",
        "increment": "CONT-02",
        "status": "SOURCE_PASS_RUNTIME_NOT_RUN" if passed == len(checks) else "SOURCE_GAPS",
        "checks_passed": passed,
        "checks_total": len(checks),
        "checks": checks,
        "runtime_status": "NOT_RUN",
        "blockers": [
            "cargo, rustc and rustfmt are unavailable in this environment",
            "the root workspace declares crates/build but that package directory is absent from the supplied repository",
            "PostgreSQL and MySQL durable adapters are CONT-03 and are not implemented by this increment",
        ],
        "limitations": [
            "Source checks inspect declarations and authored tests; they do not compile Rust.",
            "The in-memory definition registry is a test/reference adapter and loses data on process restart.",
            "Canonicalization v1 is a versioned Kelson serde_json algorithm, not a claim of RFC 8785/JCS conformance.",
            "The contracts do not implement the durable SQL stores or prove transaction/lease behavior.",
            "KF06 remains not production accepted.",
        ],
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    report = run_checks(args.root.resolve())
    rendered = json.dumps(report, indent=2, sort_keys=True) + "\n"
    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(rendered, encoding="utf-8")
    print(rendered, end="")
    return 0 if report["checks_passed"] == report["checks_total"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
