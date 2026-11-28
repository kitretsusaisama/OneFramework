from __future__ import annotations

import importlib.util
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "kf11_ingress_guard", ROOT / "scripts" / "kf11_ingress_guard.py"
)
assert SPEC and SPEC.loader
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


def test_kf11_ingress_source_contract_passes() -> None:
    result = MODULE.run_checks()
    assert result["failed"] == 0, result["checks"]
    assert result["passed"] == result["total"]


def test_kf11_guard_keeps_runtime_acceptance_blockers_explicit() -> None:
    result = MODULE.run_checks()
    assert result["phase_disposition"] == "IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED"
    blockers = "\n".join(result["acceptance_blockers"])
    assert "Rust toolchain" in blockers
    assert "Fuzz/property testing" in blockers
    assert "database-atomic compare-and-swap" in blockers


def test_kf11_guard_covers_security_boundaries() -> None:
    result = MODULE.run_checks()
    names = {item["name"] for item in result["checks"] if item["result"] == "PASS"}
    assert {
        "duplicate_sensitive_headers_fail_before_authentication",
        "tenant_and_principal_authority_are_rechecked_before_body_buffering",
        "validation_uses_iterative_budgets_before_rule_expansion",
        "if_match_uses_rfc_strong_comparison_and_distinct_precondition_results",
        "multipart_uploads_have_per_part_and_aggregate_streaming_budgets",
        "openapi_documents_error_envelopes_and_boundary_response_classes",
        "idempotency_claim_is_sha256_fingerprinted_and_fenced",
        "postgres_and_mysql_reservations_complete_inside_domain_transactions",
        "if_match_revision_reaches_database_compare_and_swap",
        "versioned_route_binding_and_appointment_cancel_are_connected",
        "conditional_etag_contract_matches_cors_and_openapi",
        "version_etag_preserves_revision_for_idempotent_conditional_replays",
        "failed_idempotent_executions_release_only_their_own_reservation",
        "durable_idempotency_schema_uses_tenant_scoped_natural_primary_keys",
    } <= names
