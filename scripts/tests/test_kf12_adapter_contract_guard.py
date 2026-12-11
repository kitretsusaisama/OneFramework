from __future__ import annotations

import importlib.util
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "kf12_adapter_contract_guard", ROOT / "scripts" / "kf12_adapter_contract_guard.py"
)
assert SPEC and SPEC.loader
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


def test_kf12_contract_guard_passes() -> None:
    result = MODULE.run_checks()
    assert result["failed"] == 0, result["checks"]
    assert result["passed"] == result["total"]


def test_every_adapter_is_v2_and_provider_qualification_is_not_overclaimed() -> None:
    result = MODULE.run_checks()
    assert result["adapter_count"] == 15
    evidence = MODULE.evidence_from_manifests(MODULE.load_manifests())
    assert evidence["schema_version"] == "2"
    assert evidence["adapter_count"] == 15
    for adapter in evidence["adapters"].values():
        assert adapter["qualification"]["status"] == "SOURCE_DECLARATION_ONLY"
        assert adapter["qualification"]["rust_native"] == "NOT_RUN"
        assert "declared_capabilities" in adapter
        assert "true_capabilities" not in adapter
        assert set(adapter["case_statuses"].values()) <= {"NOT_RUN", "UNSUPPORTED"}


def test_ambiguous_non_idempotent_operations_never_auto_retry() -> None:
    for _, manifest in MODULE.load_manifests():
        for operation in manifest["operations"].values():
            if "unknown-outcome" in operation["failure_modes"]:
                assert operation["retry_safety"] in {"never", "reconcile-after-ambiguous"}


def test_guard_keeps_runtime_acceptance_blockers_explicit() -> None:
    result = MODULE.run_checks()
    blockers = "\n".join(result["acceptance_blockers"])
    assert "Rust 1.92.0" in blockers
    assert "shutdown-under-load" in blockers
    assert "NOT_RUN" in blockers


def test_failure_matrix_covers_declared_operation_failure_modes() -> None:
    import csv
    with (ROOT / "conformance/kf12/failure-mode-matrix.csv").open(newline="", encoding="utf-8") as handle:
        rows = list(csv.DictReader(handle))
    assert len(rows) == 223
    assert all(row["qualification"] == "NOT_RUN" for row in rows)


def test_fixture_catalog_and_acceptance_contract_do_not_overclaim() -> None:
    import json
    fixtures = json.loads((ROOT / "conformance/kf12/contract-fixtures.json").read_text())
    acceptance = json.loads((ROOT / "conformance/kf12/acceptance-contract.json").read_text())
    assert len(fixtures["fixtures"]) == 23
    assert all(case["status"] == "NOT_RUN" for case in fixtures["fixtures"])
    assert acceptance["disposition"] == "IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED"
    assert acceptance["evidence"]["provider_contract_cases"] == "NOT_RUN"


def test_managed_runtime_composes_lifecycle_resilience_and_deadlines() -> None:
    runtime_source = (ROOT / "platform/eghil-adapter-kit/src/runtime.rs").read_text(encoding="utf-8")
    assert "pub struct AdapterOperationRuntime" in runtime_source
    assert "struct OperationAdmissionGate" in runtime_source
    assert "self.admission.try_enter()" in runtime_source
    assert "AdapterExecutionError::AdmissionClosed" in runtime_source
    assert "self.bulkhead.try_acquire()" in runtime_source
    assert "self.breaker.try_acquire()" in runtime_source
    assert "self.retry_policy.decide" in runtime_source
    assert "budget.try_take()" in runtime_source
    assert "tokio::time::timeout_at(operation_deadline" in runtime_source
    assert "self.admission.wait_until_idle()" in runtime_source
    assert "self.lifecycle.requires_drain_before_close()" in runtime_source
    assert "drain_closes_admission_and_waits_for_previously_accepted_operations" in runtime_source
    assert "close_drains_accepted_work_before_closing_provider_lifecycle" in runtime_source


def test_runtime_does_not_retry_ambiguous_effect_without_reconciliation() -> None:
    runtime_source = (ROOT / "platform/eghil-adapter-kit/src/runtime.rs").read_text(encoding="utf-8")
    assert "RetryDecision::ReconcileFirst" in runtime_source
    assert "AdapterExecutionError::ReconciliationRequired" in runtime_source
    assert "impl Drop for BreakerExecutionGuard" in runtime_source
    assert "self.failure();" in runtime_source
    assert "ambiguous_write_hands_off_even_when_retry_ceiling_is_one" in runtime_source
    assert "operation_errors_redact_internal_provider_diagnostics_in_debug_and_display" in runtime_source
    assert 'Self::UnknownOperation(_) => f.write_str("adapter operation is not declared")' in runtime_source


def test_runtime_fixture_catalogue_adds_integration_cases_without_claiming_execution() -> None:
    import json
    fixtures = json.loads((ROOT / "conformance/kf12/contract-fixtures.json").read_text(encoding="utf-8"))
    ids = {fixture["id"] for fixture in fixtures["fixtures"]}
    assert len(ids) == 23
    assert {
        "managed-runtime-requires-ready-lifecycle",
        "managed-runtime-composes-bulkhead-and-breaker",
        "managed-runtime-enforces-one-end-to-end-deadline",
        "managed-runtime-retries-only-contract-safe-failures",
        "managed-runtime-ambiguous-outcome-reconciliation-handoff",
        "managed-runtime-diagnostic-redaction",
        "managed-runtime-reconciles-ambiguous-final-attempt",
        "managed-runtime-drain-closes-admission-and-waits-for-accepted-work",
        "managed-runtime-close-waits-for-accepted-work-before-provider-close",
    } <= ids
    assert all(fixture["status"] == "NOT_RUN" for fixture in fixtures["fixtures"])
