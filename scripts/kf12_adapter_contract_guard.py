#!/usr/bin/env python3
"""KF12 adapter capability, lifecycle and resilience source-contract guard.

This is a source/manifest consistency guard. It does not prove Rust compilation,
provider conformance, credential rotation against live services or shutdown under load.
"""
from __future__ import annotations

import argparse
import csv
import json
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

ENUMS = {
    "consistency": {"strong", "read-after-write", "eventual", "best-effort", "provider-defined"},
    "ordering": {"none", "per-key", "per-partition", "per-stream", "transactional"},
    "durability": {"volatile", "process-local", "persistent", "provider-acknowledged", "conditional"},
    "idempotency": {"none", "naturally-idempotent", "caller-key", "provider-key", "consumer-deduplication", "transaction-bound"},
    "cancellation": {"cooperative", "before-commit", "best-effort", "unknown-after-submit", "not-applicable"},
    "retry_safety": {"never", "idempotent-only", "idempotency-key-required", "reconcile-after-ambiguous", "safe"},
}
FAILURE_MODES = {
    "timeout", "throttled", "partial-response", "tls-failure", "credential-expired",
    "connection-reset", "unavailable", "conflict", "rate-limited",
    "permanent-rejection", "unknown-outcome",
}


def read(rel: str) -> str:
    return (ROOT / rel).read_text(encoding="utf-8")


def valid_identifier(value: str, max_len: int = 128) -> bool:
    return bool(value) and len(value) <= max_len and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", value) is not None


def load_manifests() -> list[tuple[Path, dict]]:
    items = []
    for path in sorted((ROOT / "adapters").glob("*/adapter.toml")):
        items.append((path, tomllib.loads(path.read_text(encoding="utf-8"))))
    return items


def evidence_from_manifests(manifests: list[tuple[Path, dict]]) -> dict:
    adapters = {}
    for _, manifest in manifests:
        adapter = manifest["adapter"]
        adapter_id = adapter["id"]
        capabilities = manifest["capabilities"]
        cases = {}
        for case in manifest["conformance"]["declared_cases"]:
            cases[case] = "NOT_RUN"
        for case in manifest["conformance"]["skipped_cases"]:
            cases[case] = "UNSUPPORTED"
        operations = manifest["operations"]
        normalized_operations = {}
        for name, operation in operations.items():
            normalized_operations[name] = {
                "timeout_ms": operation["timeout_ms"],
                "consistency": operation["consistency"],
                "ordering": operation["ordering"],
                "durability": operation["durability"],
                "idempotency": operation["idempotency"],
                "cancellation": operation["cancellation"],
                "retry_safety": operation["retry_safety"],
                "failure_modes": operation["failure_modes"],
            }
        adapters[adapter_id] = {
            "id": adapter_id,
            "version": adapter["version"],
            "harness": manifest["conformance"]["harness"],
            "modes": adapter["modes"],
            "declared_capabilities": sorted(k for k, v in capabilities.items() if v is True),
            "declared_cases": manifest["conformance"]["declared_cases"],
            "skipped_cases": manifest["conformance"]["skipped_cases"],
            "tenant_isolation": manifest["security"]["tenant_isolation"],
            "secret_handling": manifest["security"]["secret_handling"],
            "operations": normalized_operations,
            "resilience": manifest["resilience"],
            "credential_rotation": manifest["credentials"],
            "lifecycle": manifest["lifecycle"],
            "case_statuses": cases,
            "qualification": {
                "status": "SOURCE_DECLARATION_ONLY",
                "rust_native": "NOT_RUN",
                "provider_integration": "NOT_RUN",
                "adversarial_failure_modes": "NOT_RUN",
                "shutdown_under_load": "NOT_RUN",
            },
        }
    return {
        "schema_version": "2",
        "adapter_count": len(adapters),
        "adapters": dict(sorted(adapters.items())),
    }


def run_checks() -> dict:
    manifests = load_manifests()
    checks: list[tuple[str, bool, str]] = []

    def add(name: str, passed: bool, evidence: str) -> None:
        checks.append((name, bool(passed), evidence))

    ids = [m.get("adapter", {}).get("id", "") for _, m in manifests]
    add("all_adapters_use_versioned_v2_manifests", len(manifests) >= 14 and all(m.get("schema_version") == "2" for _, m in manifests), f"{len(manifests)} adapter manifests use schema v2")
    add("adapter_ids_and_ports_are_bounded_unique_identifiers", all(valid_identifier(i) for i in ids) and len(ids) == len(set(ids)) and all(m["adapter"]["implements"] and len({p["port"] for p in m["adapter"]["implements"]}) == len(m["adapter"]["implements"]) for _, m in manifests), "IDs and port names are bounded; duplicate identities and port declarations are rejected")

    semantic_ok = True
    resilience_ok = True
    credential_ok = True
    lifecycle_ok = True
    conformance_ok = True
    for path, m in manifests:
        if "default" not in m.get("operations", {}) or len(m.get("operations", {})) < 2:
            semantic_ok = False
        for name, op in m.get("operations", {}).items():
            semantic_ok &= valid_identifier(name, 64)
            semantic_ok &= 1 <= op.get("timeout_ms", 0) <= 300000
            for key, allowed in ENUMS.items():
                semantic_ok &= op.get(key) in allowed
            failures = op.get("failure_modes", [])
            semantic_ok &= bool(failures) and len(failures) == len(set(failures)) and set(failures) <= FAILURE_MODES
            if op.get("retry_safety") == "idempotent-only":
                semantic_ok &= op.get("idempotency") != "none"
            if op.get("retry_safety") == "idempotency-key-required":
                semantic_ok &= op.get("idempotency") in {"caller-key", "provider-key", "consumer-deduplication", "transaction-bound"}
            if op.get("retry_safety") == "safe":
                semantic_ok &= op.get("idempotency") != "none"
            if op.get("retry_safety") == "reconcile-after-ambiguous":
                semantic_ok &= "unknown-outcome" in failures and op.get("idempotency") in {"caller-key", "provider-key", "consumer-deduplication", "transaction-bound"}
            if "unknown-outcome" in failures:
                semantic_ok &= op.get("retry_safety") in {"never", "reconcile-after-ambiguous"}
            if op.get("cancellation") == "unknown-after-submit":
                semantic_ok &= op.get("retry_safety") != "safe"
        r = m.get("resilience", {})
        attempts = r.get("max_attempts", 0)
        resilience_ok &= 1 <= attempts <= 8
        resilience_ok &= 0 <= r.get("initial_backoff_ms", -1) <= r.get("max_backoff_ms", -1) <= 300000
        resilience_ok &= attempts == 1 or (r.get("retry_budget_per_minute", 0) > 0 and r.get("total_retry_budget_ms", 0) > 0)
        resilience_ok &= (attempts == 1 and r.get("total_retry_budget_ms") == 0) or (attempts > 1 and r.get("total_retry_budget_ms", 0) <= 600000)
        resilience_ok &= 0 < r.get("breaker_failure_threshold", 0) and 0 < r.get("breaker_cooldown_ms", 0)
        resilience_ok &= 0 < r.get("max_in_flight", 0) <= 100000
        c = m.get("credentials", {})
        credential_ok &= bool(c.get("source"))
        if c.get("strategy") == "not-applicable":
            credential_ok &= c.get("source") == "none" and c.get("overlap_secs") == 0 and c.get("refresh_timeout_ms") == 0 and c.get("revocation_timeout_secs") == 0 and c.get("require_readiness_before_swap") is False
        else:
            credential_ok &= c.get("source") == "secret-provider"
            credential_ok &= 0 < c.get("refresh_timeout_ms", 0) <= 300000 and 0 < c.get("revocation_timeout_secs", 0) <= 86400
            credential_ok &= c.get("require_readiness_before_swap") is True
        life = m.get("lifecycle", {})
        lifecycle_ok &= life.get("readiness") in {"process", "dependency-check", "provider-probe"}
        lifecycle_ok &= 1 <= life.get("start_timeout_ms", 0) <= 300000
        lifecycle_ok &= 1 <= life.get("readiness_timeout_ms", 0) <= 30000
        lifecycle_ok &= 1 <= life.get("health_timeout_ms", 0) <= 30000
        lifecycle_ok &= 1 <= life.get("drain_timeout_ms", 0) <= 900000
        lifecycle_ok &= 1 <= life.get("close_timeout_ms", 0) <= 300000
        declared = m.get("conformance", {}).get("declared_cases", [])
        skipped = m.get("conformance", {}).get("skipped_cases", [])
        conformance_ok &= len(declared) == len(set(declared)) and len(skipped) == len(set(skipped))
        conformance_ok &= not (set(declared) & set(skipped))

    add("operation_contracts_define_consistency_order_durability_idempotency_cancellation_retry_and_failures", semantic_ok, "all adapters have operation-specific contracts plus an explicit fallback; ambiguous writes cannot be blindly retried")
    add("retry_budget_breaker_and_bulkhead_limits_are_explicit", resilience_ok, "attempts, backoff, per-minute budget, total retry-time budget, breaker threshold/cooldown and max concurrency are bounded")
    add("credential_rotation_uses_secret_provider_and_deadlines", credential_ok, "live adapter credentials reference SecretProvider, require readiness-before-swap, and bound overlap, refresh and revocation windows")
    add("lifecycle_start_readiness_health_drain_and_close_deadlines_are_explicit", lifecycle_ok, "each adapter declares separate bounded start, readiness, health, drain and close deadlines")
    add("conformance_declarations_are_unique_and_skips_are_not_claimed_as_tests", conformance_ok, "declared and skipped cases are disjoint and unique")

    contract = read("platform/eghil-adapter-kit/src/contract.rs")
    lifecycle = read("platform/eghil-adapter-kit/src/lifecycle.rs")
    resilience = read("platform/eghil-adapter-kit/src/resilience.rs")
    runtime = read("platform/eghil-adapter-kit/src/runtime.rs")
    host = read("platform/eghil-adapter-kit/src/host.rs")
    managed_storage = read("crates/adapters/src/storage/managed.rs")
    adapters_cargo = read("crates/adapters/Cargo.toml")
    credentials = read("platform/eghil-adapter-kit/src/credentials.rs")
    conformance = read("platform/eghil-adapter-kit/src/conformance.rs")
    config_redaction = read("platform/eghil-configuration/src/redaction.rs")
    secret_type = read("platform/eghil-core/src/secret.rs")

    add("manifest_semantics_reject_inconsistent_retry_idempotency_and_ambiguous_outcomes", all(x in contract for x in ["RetrySafety::IdempotentOnly", "IdempotencyGuarantee::None", "FailureMode::UnknownOutcome", "ReconcileAfterAmbiguous", "timeout_ms must be within"]), "typed validation prevents unsafe retry claims and bounds operation deadlines")
    add("adapter_lifecycle_has_explicit_state_machine_and_no_constructor_io_contract", all(x in lifecycle for x in ["Constructed", "Configured", "Starting", "Ready", "Draining", "Drained", "Closed", "Failed", "validate_config", "readiness", "health", "drain", "close", "deadlines.start", "deadlines.readiness", "deadlines.health", "deadlines.drain", "deadlines.close", "tokio::time::timeout"]), "controller serializes configure/start/readiness/health/drain/close with separate finite deadlines")
    add("managed_runtime_is_exported_by_adapter_kit", "pub mod runtime;" in read("platform/eghil-adapter-kit/src/lib.rs") and "pub use runtime::" in read("platform/eghil-adapter-kit/src/lib.rs"), "managed execution boundary is a public, reusable adapter-kit module")
    add("host_supervisor_is_exported_and_owns_long_lived_runtimes", "pub mod host;" in read("platform/eghil-adapter-kit/src/lib.rs") and "pub use host::" in read("platform/eghil-adapter-kit/src/lib.rs") and all(token in host for token in ["pub struct AdapterHostSupervisor", "pub fn register", "pub async fn start", "pub async fn shutdown", "self.rollback_through(index).await", "self.adapters.iter().rev()"]), "host supervisor registers runtimes once, starts in registration order, rolls back partial starts and closes in reverse order")
    add("managed_memory_storage_factory_routes_every_operation_through_runtime", all(token in managed_storage for token in ["pub struct ManagedInMemoryBlobStore", "AdapterOperationRuntime::from_manifest", '.execute(\n                    "put"', '.execute(\n                    "get"', '.execute(\n                    "delete"', "pub fn runtime_handle", "struct InMemoryBlobStoreLifecycle"]), "reference memory storage uses its truthful volatile manifest and routes put/get/delete through one long-lived runtime instance")
    add("adapter_host_and_managed_storage_are_available_without_database_features", "eghil-adapter-kit = { workspace = true }" in adapters_cargo and "eghil-foundation = { workspace = true }" in adapters_cargo and '"dep:eghil-adapter-kit"' not in adapters_cargo and '"dep:eghil-foundation"' not in adapters_cargo, "managed adapter runtime integration is available in the adapters crate's default feature set")
    add("failed_or_partial_start_must_drain_before_close", "start_attempted: bool" in lifecycle and "if !safe_without_drain && !state.drained" in lifecycle and "failed_partial_start_must_still_drain_before_close" in lifecycle, "even a timed-out/failed start is treated as potentially resource-owning and cannot be closed before drain")
    add("lifecycle_drain_refuses_to_close_with_unfinished_accepted_work", "report.completed < report.in_flight_at_start" in lifecycle and "report.timed_out" in lifecycle, "drain cannot report success when accepted work remains incomplete")
    add("managed_runtime_is_constructed_from_validated_v2_manifest_and_matching_lifecycle_deadlines", all(x in runtime for x in ["manifest.validate()", "manifest.schema_version != \"2\"", "LifecycleDeadlines::from_manifest", "lifecycle.deadlines() != declared_deadlines", "RetryPolicy::from_spec", "RetryBudget::from_spec", "CircuitBreaker::from_spec", "Bulkhead::from_spec"]), "one managed runtime derives resilience and lifecycle controls from the same validated v2 manifest")
    add("managed_runtime_gates_operations_with_atomic_lifecycle_admission", all(x in runtime for x in ["struct OperationAdmissionGate", "fn try_enter(self: &Arc<Self>)", "self.admission.try_enter()", "AdapterExecutionError::AdmissionClosed", "pub async fn configure", "pub async fn start", "pub async fn drain", "pub async fn close"]), "operation leases and drain admission closure share one mutex; lifecycle methods are serialized so a stale Ready check cannot race shutdown")
    add("managed_runtime_drain_waits_for_accepted_work_with_one_bounded_deadline", all(x in runtime for x in ["self.admission.close();", "self.admission.wait_until_idle()", "tokio::time::timeout_at(deadline", "self.lifecycle.requires_drain_before_close()", "struct OperationAdmissionPermit", "impl Drop for OperationAdmissionPermit"]) and "AdapterState::Draining" in lifecycle, "drain/close stop new work, wait for accepted leases under the manifest deadline, and retry an interrupted Draining transition")
    add("managed_runtime_bounds_total_operation_by_caller_deadline_and_manifest_timeout", "(started + Duration::from_millis(semantics.timeout_ms)).min(caller_deadline)" in runtime and "tokio::time::timeout_at(operation_deadline" in runtime and "sleep_until(wake_at)" in runtime and "T: Send" in runtime and "Fut: Future<Output = Result<T, OperationFailure>> + Send" in runtime, "the operation timeout covers attempts and backoff as a whole rather than resetting on every retry; provider futures/results are spawn-safe")
    add("managed_runtime_composes_bulkhead_breaker_and_retry_budget_on_every_attempt", all(x in runtime for x in ["self.bulkhead.try_acquire()", "self.breaker.try_acquire()", "self.retry_policy.decide", "budget.try_take()", "Arc<RetryBudget>"]), "one execution path combines bounded concurrency, breaker admission and shared retry budget")
    add("managed_runtime_never_blindly_retries_ambiguous_outcomes", all(x in runtime for x in ["RetryDecision::ReconcileFirst", "AdapterExecutionError::ReconciliationRequired", "failure.ambiguous_outcome", "RetrySafety::IdempotencyKeyRequired", "RetrySafety::ReconcileAfterAmbiguous"]), "ambiguous effects yield a refusal or explicit reconciliation hand-off; no generic automatic retry path exists")
    add("managed_runtime_cancellation_releases_breaker_probe_and_bulkhead_permit", "struct BreakerExecutionGuard" in runtime and "impl Drop for BreakerExecutionGuard" in runtime and "self.failure();" in runtime and "BulkheadPermit" in runtime, "task cancellation or panic marks an outstanding breaker permit failed and RAII releases bounded concurrency")
    add("managed_runtime_redacts_idempotency_key_and_emits_low_cardinality_events", all(x in runtime for x in ["impl fmt::Debug for AttemptContext", "[REDACTED]", "pub struct AdapterRuntimeEvent", "pub enum AdapterRuntimeRejection", "MAX_IDEMPOTENCY_KEY_BYTES"]), "attempt diagnostics redact keys and runtime events omit tenant, payload and credential material")
    add("managed_runtime_error_debug_and_display_omit_provider_diagnostics", all(x in runtime for x in ["impl fmt::Debug for OperationFailure", "impl fmt::Debug for AdapterExecutionError", "cause_category", "diagnostics belong in a separately reviewed, redacted logging path.", "Self::UnknownOperation(_) => f.write_str(\"adapter operation is not declared\")", "write!(f, \"adapter retry denied ({reason:?}, category {:?})\", cause.category)"]) and "error.public_message" not in runtime and "cause.public_message" not in runtime, "runtime error traits expose bounded categories without forwarding raw provider diagnostics or arbitrary operation input")
    add("retries_are_operation_aware_and_require_explicit_safety", all(x in resilience for x in ["RetrySafety::Never", "RetrySafety::IdempotentOnly", "RetrySafety::IdempotencyKeyRequired", "RetrySafety::ReconcileAfterAmbiguous", "RetryDecision::ReconcileFirst", "RetryDecision::RetryAfter", "MissingIdempotencyKey"]), "retry decision is made against operation contract, key presence, ambiguous outcome, attempt and elapsed budget")
    ambiguity_position = resilience.find("if ambiguous_outcome")
    retryability_position = resilience.find("if !retryable_error")
    attempts_position = resilience.find("if attempt >= self.max_attempts")
    add("ambiguous_outcomes_reconcile_before_retryability_and_retry_exhaustion", 0 <= ambiguity_position < retryability_position < attempts_position, "reconciliation is a correctness hand-off, not a retry; it cannot be suppressed by non-retryable classification, attempt ceiling or exhausted retry budget")
    add("retry_controls_are_constructed_from_versioned_manifest_values", ("pub fn from_spec(spec: &ResilienceSpec)" in resilience and resilience.count("pub fn from_spec(spec: &ResilienceSpec)") >= 4 and "total_retry_budget_ms" in resilience and all(x in resilience for x in ["impl RetryBudget", "impl CircuitBreaker", "impl Bulkhead"])), "retry policy, budget, breaker and bulkhead limits come from the validated manifest rather than shadow constants")
    add("retry_budget_is_shared_via_arc_and_time_windowed", "pub struct RetryBudget" in resilience and "pub fn new(capacity: u32, window: Duration) -> Result<Arc<Self>" in resilience and "VecDeque<Instant>" in resilience and "state.attempts.front()" in resilience and "state.attempts.len() >= self.capacity as usize" in resilience, "shared Arc sliding-window budget enforces a strict per-process quota; it remains process-local and must not be mistaken for cluster-wide coordination")
    add("circuit_breaker_has_single_half_open_probe_and_stale_completion_fence", "probe_in_flight" in resilience and "BreakerState::HalfOpen" in resilience and "late completion from an older breaker epoch" in resilience, "only one half-open probe may run and completions from an old epoch cannot close a newer open breaker")
    add("bulkhead_is_fail_fast_without_unbounded_waiter_queue", "try_acquire_owned()" in resilience and "Fail-fast bounded concurrency" in resilience, "semaphore permits bound in-flight operations; saturation fails without building an unbounded waiter queue")
    add("credential_rotation_is_monotonic_overlap_bounded_ready_before_swap_and_revocable", all(x in credentials for x in ["pub async fn prepare_and_rotate", "validate_ready", "MAX_OVERLAP_MS", "previous_valid_until_epoch_ms", "pub fn permits_generation", "pub fn revoke", "control.revoked.store(true", "generation <= current_generation"]), "new credential must pass a bounded readiness check before atomic activation; leases are overlap bounded and revocation invalidates previously issued handles")
    add("credential_leases_check_expiry_and_revocation_at_use_time", "pub fn with_value<R>(&self, now_epoch_ms: u64" in credentials and "self.control.allows(now_epoch_ms" in credentials and "revoked_generation_invalidates_already_issued_leases" in credentials, "a retained lease cannot access material after its validity window or revocation gate closes")
    add("credential_diagnostic_handles_redact_material", "impl<T> fmt::Debug for CredentialLease<T>" in credentials and '"[REDACTED]"' in credentials and "credential_diagnostic_handles_redact_material" in credentials, "credential lease Debug omits T and regression test uses a canary secret")
    add("conformance_matrix_distinguishes_declarations_from_executed_evidence", all(x in conformance for x in ["CaseEvidenceStatus::NotRun", "QualificationStatus::SourceDeclarationOnly", "QualificationStatus::NotRun", "duplicate adapter manifest identity"]), "the generated matrix labels declarations NOT_RUN; duplicate manifest identities fail instead of overwriting evidence")
    add("existing_secret_provider_and_redaction_primitives_are_reused", "pub fn redact_key_value" in config_redaction and "pub struct Secret(Vec<u8>)" in secret_type and "impl std::fmt::Debug for Secret" in secret_type and "RotationCoordinator" in read("platform/eghil-configuration/src/secrets.rs"), "the adapter contract builds on SecretProvider, redacted Secret values and prepare-validate-swap rotation instead of introducing a second secret store")
    schema = json.loads(read("conformance/schemas/capability-manifest.v2.schema.json"))
    add("json_schema_v2_is_strict_and_covers_operation_resilience_credentials_lifecycle", schema.get("$id", "").endswith("capability-manifest.v2.schema.json") and set(schema.get("required", [])) >= {"schema_version", "operations", "resilience", "credentials", "lifecycle"} and schema.get("additionalProperties") is False and set(schema["properties"]["lifecycle"]["required"]) >= {"start_timeout_ms", "readiness_timeout_ms", "health_timeout_ms", "drain_timeout_ms", "close_timeout_ms"} and "total_retry_budget_ms" in schema["properties"]["resilience"]["required"] and len(schema["properties"]["credentials"].get("allOf", [])) == 2, "draft 2020-12 schema enforces complete lifecycle budgets, total retry budget and credential strategy/source invariants")

    evidence = evidence_from_manifests(manifests)
    evidence_path = ROOT / "conformance/evidence/adapters.json"
    matrix_path = ROOT / "conformance/kf12/adapter-capability-matrix.json"
    disk_matches = False
    try:
        disk = json.loads(evidence_path.read_text(encoding="utf-8"))
        disk_matches = disk == evidence
    except (OSError, json.JSONDecodeError):
        pass
    add("checked_in_conformance_evidence_matches_v2_manifests", disk_matches, "conformance/evidence/adapters.json is deterministic output of current adapter.toml declarations with provider qualification still NOT_RUN")
    add("capability_matrix_labels_manifest_claims_as_declarations_not_verified_truth", "declared_capabilities" in json.dumps(evidence) and "true_capabilities" not in json.dumps(evidence), "matrix uses declared_capabilities and never represents unexecuted provider claims as true capabilities")
    matrix_matches = False
    try:
        matrix = json.loads(matrix_path.read_text(encoding="utf-8"))
        matrix_matches = matrix == evidence
    except (OSError, json.JSONDecodeError):
        pass
    add("kf12_machine_readable_matrix_is_versioned_and_not_overclaimed", matrix_matches and evidence["schema_version"] == "2" and all(a["qualification"]["status"] == "SOURCE_DECLARATION_ONLY" for a in evidence["adapters"].values()), "KF12 matrix version 2 separates declared capabilities from unrun native/provider/adversarial/shutdown qualification")
    fixtures_ok = False
    failure_matrix_ok = False
    acceptance_ok = False
    try:
        fixture_catalog = json.loads(read("conformance/kf12/contract-fixtures.json"))
        fixtures_ok = fixture_catalog.get("phase") == "KF12" and bool(fixture_catalog.get("fixtures")) and all(item.get("status") == "NOT_RUN" for item in fixture_catalog["fixtures"])
    except (OSError, json.JSONDecodeError, KeyError):
        pass
    try:
        with (ROOT / "conformance/kf12/failure-mode-matrix.csv").open(newline="", encoding="utf-8") as handle:
            failure_rows = list(csv.DictReader(handle))
        expected_rows = sum(len(op["failure_modes"]) for _, manifest in manifests for op in manifest["operations"].values())
        failure_matrix_ok = len(failure_rows) == expected_rows and all(row.get("qualification") == "NOT_RUN" and row.get("adapter_id") in set(ids) for row in failure_rows)
    except (OSError, KeyError, csv.Error):
        pass
    try:
        acceptance = json.loads(read("conformance/kf12/acceptance-contract.json"))
        acceptance_ok = acceptance.get("phase") == "KF12" and acceptance.get("disposition") == "IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED" and any(gate.get("status") == "BLOCKED" for gate in acceptance.get("acceptance_gates", []))
    except (OSError, json.JSONDecodeError):
        pass
    add("provider_independent_fixture_catalog_is_authored_without_claiming_execution", fixtures_ok, "shared contract fixture catalogue exists and all cases remain NOT_RUN until executed")
    add("failure_mode_matrix_covers_every_declared_operation_failure_and_remains_not_run", failure_matrix_ok, "failure-mode CSV is derived from every adapter operation and never upgrades declarations into provider test evidence")
    add("acceptance_contract_keeps_runtime_and_predecessor_gates_explicit", acceptance_ok, "machine-readable exit gates preserve native/provider/lifecycle and KF10/KF11 predecessor blockers")

    failures = sum(1 for _, passed, _ in checks if not passed)
    return {
        "phase": "KF12",
        "phase_disposition": "IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED",
        "total": len(checks),
        "passed": len(checks) - failures,
        "failed": failures,
        "adapter_count": len(manifests),
        "checks": [
            {"name": name, "result": "PASS" if passed else "FAIL", "evidence": evidence_text}
            for name, passed, evidence_text in checks
        ],
        "acceptance_blockers": [
            "Rust 1.92.0 cargo metadata, formatting, check, test, Clippy and doc-test execution remains NOT_RUN because the workspace lacks crates/build and this environment has no Rust toolchain.",
            f"Each declared adapter manifest still needs its shared contract suite executed. The memory reference adapter now has concrete source wiring, but its Rust/provider tests remain NOT_RUN; external provider modes also remain NOT_RUN.",
            "Provider outage, 429/throttling, partial response, timeout, TLS failure, expired credential and connection reset tests require live provider fixtures and are NOT_RUN.",
            "Duplicate/delayed delivery, provider idempotency and unknown-outcome reconciliation need multi-process/live infrastructure evidence; static semantics are not proof.",
            "Credential rotation/revocation must be wired to each adapter's connection/pool refresh path and validated against live SecretProvider events; the generic generation registry is only a source primitive.",
            "shutdown-under-load drain/close, cancellation safety and no-durable-intent-loss qualification is NOT_RUN.",
            "AdapterOperationRuntime now has atomic admission leases and drain-before-close; one process-local memory-storage reference adapter and a host supervisor are wired, while the remaining external-provider directories are manifest-only declarations and lack concrete factories.",
            "KF10 and KF11 predecessor phases remain NOT_ACCEPTED; tenant authority, resource-wide isolation and ingress contract gaps remain release dependencies.",
        ],
        "limitations": [
            "The generated adapter matrix is derived from declarations only; every case is NOT_RUN or explicitly unsupported.",
            "RetryBudget is process-local; a multi-replica adapter requires a shared budget or a documented, measured acceptance of multiplied retry capacity.",
            "The managed runtime composes circuit breaker and bulkhead primitives; only the process-local memory-storage reference adapter is wired end-to-end. External-provider wiring, production metrics and live tests remain open.",
            "Provider Lifecycle::drain implementations must resume idempotently after cancellation/timeout; the shared controller now permits a repeated drain from Draining but provider behavior is unqualified.",
            "CredentialGenerationRegistry manages metadata and opaque Arc handles; it does not fetch secrets, construct a pool, validate a new connection, or revoke provider credentials by itself.",
            "No Rust code was compiled or executed in this environment.",
        ],
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--report", default="target/kf12/adapter-contract-guard.json")
    parser.add_argument("--write-evidence", action="store_true")
    args = parser.parse_args()
    result = run_checks()
    report_path = ROOT / args.report
    report_path.parent.mkdir(parents=True, exist_ok=True)
    report_path.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    if args.write_evidence:
        evidence = evidence_from_manifests(load_manifests())
        (ROOT / "conformance/evidence/adapters.json").write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
        (ROOT / "conformance/kf12/adapter-capability-matrix.json").parent.mkdir(parents=True, exist_ok=True)
        (ROOT / "conformance/kf12/adapter-capability-matrix.json").write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
        # Refresh the in-memory check result after writing files.
        result = run_checks()
        report_path.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    for check in result["checks"]:
        print(f"{check['result']:4} {check['name']}: {check['evidence']}")
    print(f"KF12 source guard: {result['passed']}/{result['total']} passed; {result['failed']} failed")
    return 0 if result["failed"] == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
