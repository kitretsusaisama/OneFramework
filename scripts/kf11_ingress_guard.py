#!/usr/bin/env python3
"""KF11 HTTP/API ingress source-contract guard.

This is a static source guard. It is not a Rust compiler, live HTTP server,
proxy-chain test, fuzz run, PostgreSQL concurrency test, or release acceptance.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(rel: str) -> str:
    return (ROOT / rel).read_text(encoding="utf-8")


def run_checks() -> dict:
    ingress = read("platform/eghil-http/src/ingress.rs")
    middleware = read("platform/eghil-http/src/middleware.rs")
    validation = read("platform/eghil-validation/src/validator.rs")
    cache = read("platform/eghil-http/src/cache.rs")
    pagination = read("platform/eghil-http/src/pagination.rs")
    upload = read("platform/eghil-http/src/upload.rs")
    file_config = read("platform/eghil-configuration/src/lib.rs")
    upload_routes = read("examples/eghil-host-demo/src/upload_routes.rs")
    graph = read("examples/eghil-host-demo/src/graph_routes.rs")
    resource = read("platform/eghil-http/src/resource.rs")
    openapi = read("automation/eghil-codegen/src/openapi.rs")
    idempotency = read("platform/eghil-engine/src/idempotency.rs")
    engine = read("platform/eghil-engine/src/engine.rs")
    pg_idempotency = read("crates/adapters/src/database/postgres/store.rs")
    mysql_idempotency = read("crates/adapters/src/database/mysql/store.rs")
    pg_tx = read("crates/adapters/src/database/postgres/tx.rs")
    mysql_tx = read("crates/adapters/src/database/mysql/tx.rs")
    model_runtime = read("platform/eghil-entities/src/runtime.rs")
    appointments = read("examples/app-appointments/src/lib.rs")
    appointment_repo = read("platform/eghil-repo-appointments/src/lib.rs")
    registry = read("platform/eghil-registry/src/lib.rs")
    cors_config = read("platform/eghil-configuration/src/lib.rs")

    checks: list[tuple[str, bool, str]] = []

    def add(name: str, passed: bool, evidence: str) -> None:
        checks.append((name, bool(passed), evidence))

    add(
        "ingress_budgets_bound_target_path_query_headers_and_key",
        all(marker in ingress for marker in [
            "max_request_target_bytes", "max_path_bytes", "max_query_bytes",
            "max_header_count", "max_header_bytes", "max_body_bytes",
            "max_idempotency_key_bytes",
        ]) and "headers.iter().count() > limits.max_header_count" in ingress,
        "raw request target, path, query, header-pair count/bytes, declared body and idempotency-key are bounded before route extraction",
    )
    add(
        "duplicate_sensitive_headers_fail_before_authentication",
        all(f'"{name}"' in ingress for name in [
            "authorization", "content-length", "content-type", "host",
            "idempotency-key", "if-match", "if-none-match", "traceparent",
            "x-forwarded-for", "x-forwarded-host",
        ]) and "headers.get_all(&name).iter().count() > 1" in ingress,
        "duplicate authorization, framing, content type, host, correlation, idempotency and forwarding headers are refused",
    )
    add(
        "path_and_query_normalization_ambiguities_are_rejected",
        "decode_percent_segment" in ingress
        and "double-encoded path segments are not allowed" in ingress
        and "decoded.contains('/')" in ingress
        and "decoded == \".\" || decoded == \"..\"" in ingress
        and "decode_query_component" in ingress
        and "duplicate security-sensitive parameter" in ingress
        and "prohibited control byte" in ingress,
        "encoded separators, traversal, malformed/double encoding, query control bytes and duplicate security-relevant query keys are refused",
    )
    add(
        "content_type_and_message_framing_are_unambiguous",
        "valid_media_type(raw)" in ingress
        and "multipart/form-data requires a non-empty boundary" in ingress
        and "if length > max_body_bytes as u64" in ingress
        and "content-length and transfer-encoding cannot be combined" in ingress
        and "unsupported transfer-encoding" in ingress,
        "MIME token/parameter grammar, required multipart boundary, decimal Content-Length and single chunked transfer framing are enforced",
    )
    add(
        "api_version_deprecation_policy_is_boot_validated_and_emitted",
        "select_api_version(path, &config.api)?" in ingress
        and "current API version must be present in the supported set" in ingress
        and "valid_http_date(value)" in ingress
        and 'insert("x-api-version", value)' in ingress
        and 'insert("deprecation", value)' in ingress
        and 'insert("sunset", value)' in ingress
        and "successor-version" in ingress,
        "versioned /api paths are explicit; current/supported/deprecated configuration is checked at composition and response metadata is emitted",
    )
    order_start = middleware.find("pub fn apply(self, router: axum::Router)")
    layer_markers = [
        "CatchPanicLayer::custom", "rate_limit_fn", "maintenance_fn", "self.cors.layer()",
        "DefaultBodyLimit::max", "body_limit_fn", "timeout_fn", "crate::ingress::ingress_fn",
        "from_fn(trace_fn)", "from_fn(request_id_fn)",
    ]
    positions = [middleware.find(marker, order_start) for marker in layer_markers]
    add(
        "admission_layer_composition_preserves_outer_to_inner_order",
        order_start >= 0 and all(pos >= 0 for pos in positions) and positions == sorted(positions)
        and "axum runs the LAST-attached layer first" in middleware,
        "effective request flow is request-id → trace → ingress → timeout → body limits → CORS → maintenance → rate limit → panic boundary → host router",
    )
    add(
        "accepted_socket_peer_is_injected_before_proxy_and_rate_limit_policy",
        "let peer = stream.peer_addr().ok()" in read("examples/eghil-host-demo/src/lib.rs")
        and "ConnectInfo(peer)" in read("examples/eghil-host-demo/src/lib.rs")
        and "client_key_with_peer" in middleware,
        "the custom TCP accept loop captures the real peer socket address and injects ConnectInfo before the router resolves trusted proxy hops",
    )
    add(
        "traceparent_and_request_id_are_strictly_validated",
        "parts[0] != \"00\"" in middleware
        and "parts[1].len() != 32" in middleware
        and "parts[2].len() != 16" in middleware
        and "parts[3].len() != 2" in middleware
        and "parts[1].bytes().all(|b| b == b'0')" in middleware
        and "parsed.hyphenated().to_string().eq_ignore_ascii_case(raw)" in ingress,
        "W3C trace context rejects invalid lengths, zero identifiers and unsupported versions; request IDs require canonical UUID form",
    )
    live_identity = graph.find("require_live_execution_identity(")
    body_read = graph.find("axum::body::to_bytes(req.into_body(), state.body_limit)")
    add(
        "tenant_and_principal_authority_are_rechecked_before_body_buffering",
        live_identity >= 0 and body_read > live_identity
        and "credential tenant does not match the resolved host tenant" in graph,
        "graph HTTP verifies credential/host tenant agreement and live principal membership before buffering or parsing the body",
    )
    add(
        "typed_idempotency_key_flows_from_ingress_to_engine_gate",
        "RequestIdempotencyKey" in ingress
        and "ingress_idempotency_key" in graph
        and graph.find("ingress_idempotency_key") < body_read
        and "IdempotencyKey(key.0)" in graph
        and "IdempotencyKey(v.to_owned())" in graph,
        "the admission-validated idempotency key is carried in request extensions to the engine; standalone hosts use the same bounded fallback grammar",
    )
    add(
        "validation_uses_iterative_budgets_before_rule_expansion",
        all(marker in validation for marker in [
            "pub struct ValidationLimits", "max_depth: 32", "max_nodes: 10_000",
            "max_collection_items: 1_000", "max_string_bytes: 64 * 1024",
            "max_fields: 256", "let mut pending = vec![(input, 0usize)]",
            "validate_request_budget(input, &self.specs, self.limits)",
        ]) and "pending.extend(items.values()" in validation,
        "iterative tree walk bounds depth, nodes, object/array width, strings, schema fields and field-path expansion before per-field validation",
    )
    add(
        "if_match_uses_rfc_strong_comparison_and_distinct_precondition_results",
        "parse_entity_tag_list" in cache
        and "!candidate.weak" in cache
        and "pub fn evaluate_if_match" in cache
        and "IfMatchError::Required" in cache
        and "IfMatchError::Failed" in cache
        and "database's atomic version predicate" in cache,
        "ETag lists are parsed without splitting quoted commas; If-Match uses strong comparison and distinguishes 428 from 412, while documenting DB CAS responsibility",
    )
    add(
        "pagination_cursors_are_bounded_signed_and_identifier_safe",
        "must not appear more than once" in pagination
        and "saturating_mul(self.per_page)" in pagination
        and "cursor.len() > 4096" in pagination
        and "fn valid_cursor_column" in pagination
        and "constant_time_eq(mac, &expected)" in pagination,
        "duplicate pagination selectors, offset overflow, oversized cursors, unsafe SQL anchor identifiers and invalid MACs fail closed",
    )
    add(
        "multipart_uploads_have_per_part_and_aggregate_streaming_budgets",
        "pub max_total_bytes: usize" in upload
        and upload.count("total_bytes.saturating_add(chunk.len()) > limits.max_total_bytes") == 2
        and "for file in &stored" in upload
        and "aggregate_multipart_budget_is_enforced_and_prior_files_are_rolled_back" in upload
        and "pub max_total_bytes: usize" in file_config
        and "max_total_bytes: 64 * 1024 * 1024" in file_config
        and "max_total_bytes: section.max_total_bytes" in upload_routes,
        "streaming field/file reads enforce per-part plus configured aggregate request budgets, with rollback of objects written before a later violation",
    )
    add(
        "response_presentation_exposes_explicit_resource_dto_contracts",
        "pub trait HttpResource" in resource
        and "type Source;" in resource
        and "fn from_source(source: &Self::Source) -> Value" in resource
        and "pub struct TypedResource" in read("platform/eghil-http/src/viewmodel.rs"),
        "typed source-to-wire presenters exist; this does not yet prove every legacy handler has migrated away from ad-hoc JSON values",
    )
    add(
        "openapi_documents_error_envelopes_and_boundary_response_classes",
        all(f'"{status}"' in openapi for status in [
            "400", "401", "403", "404", "409", "412", "413", "414",
            "415", "422", "428", "429", "431", "500", "501", "502", "503", "504",
        ])
        and '"ErrorEnvelope"' in openapi
        and '"additionalProperties": false' in openapi
        and '"x-eghil-capability"' in openapi
        and '"x-eghil-plane"' in openapi,
        "OpenAPI 3.1 emitter describes shared success/error envelope, expected HTTP failures, closed schema objects and Eghil plane/capability metadata",
    )
    add(
        "idempotency_claim_is_sha256_fingerprinted_and_fenced",
        "Sha256::digest(bytes)" in idempotency
        and 'object.remove("_bindings")' in idempotency
        and "pub struct IdempotencyClaim" in idempotency
        and "token: Uuid" in idempotency
        and "ClaimOutcome::InProgress" in idempotency
        and "payload_hash_ignores_host_resolved_binding_state_but_keeps_preconditions" in idempotency,
        "request fingerprints use SHA-256, ignore volatile host-resolved binding records, retain the caller's precondition, and carry a server-minted fencing token",
    )
    add(
        "postgres_and_mysql_reservations_complete_inside_domain_transactions",
        "SELECT payload_hash, status, result, claim_token" in pg_idempotency
        and "FOR UPDATE" in pg_idempotency
        and "SELECT payload_hash, status, result, claim_token" in mysql_idempotency
        and "acquire_for_execution(ctx)" in mysql_idempotency
        and "supports_transactional_idempotency(&self) -> bool { true }" in pg_tx
        and "supports_transactional_idempotency(&self) -> bool { true }" in mysql_tx
        and "SET status = 'completed', result" in pg_tx
        and "SET status = 'completed', result" in mysql_tx
        and pg_tx.find("idempotency receipt completion") < pg_tx.find(".commit()")
        and mysql_tx.find("idempotency receipt completion") < mysql_tx.find(".commit()"),
        "both SQL adapters lock and validate the reservation token, then persist the replay receipt before COMMIT; MySQL tenant claims use the tenant-isolated pool registry",
    )
    add(
        "if_match_revision_reaches_database_compare_and_swap",
        "pub fn update_if_version(" in model_runtime
        and "supplied_expected_version.unwrap_or(current)" in model_runtime
        and 'FieldFilter::eq(column.clone(), Json::from(expected_n))' in model_runtime
        and "store.update_filtered(" in model_runtime
        and "PRECONDITION_FAILED" in model_runtime
        and "update_if_version_pins_the_caller_revision_not_the_fresh_pre_read" in model_runtime,
        "the HTTP-supplied revision is pinned into the model store's atomic id+version predicate, and a losing race maps to 412",
    )
    add(
        "versioned_route_binding_and_appointment_cancel_are_connected",
        "require_if_match" in registry
        and "version_column" in registry
        and "revision_from_if_match" in graph
        and 'object.remove("_bindings")' in graph
        and 'object.remove("_preconditions")' in graph
        and 'preconditions_map.insert(binding.param.clone()' in graph
        and '"_preconditions"' in graph
        and "pub struct ShowHandler" in appointments
        and "expected_version" in appointments
        and '.version_column("version")' in appointment_repo
        and "update_if_version(" in appointment_repo,
        "versioned GET binding emits a revision ETag; mutation binding rejects missing/stale/malformed If-Match and the appointment handler forwards the exact revision to CAS",
    )
    add(
        "conditional_etag_contract_matches_cors_and_openapi",
        '"name": "If-Match"' in openapi
        and '"name": "If-None-Match"' in openapi
        and 'let response_200 = response_contract' in openapi
        and 'entry("headers".into())' in openapi
        and '.insert("304".into()' in openapi
        and '"if-match".into()' in middleware
        and '"idempotency-key".into()' in middleware
        and '"etag".into()' in middleware
        and ".expose_headers(ExposeHeaders::list(exposed))" in middleware
        and "pub expose_headers: Vec<String>" in cors_config,
        "OpenAPI documents conditional request/response headers, 304/412/428 outcomes, and CORS allows If-Match while exposing ETag to browser clients",
    )
    add(
        "durable_idempotency_schema_uses_tenant_scoped_natural_primary_keys",
        "PRIMARY KEY (tenant_scope, operation, key)" in read("database/migrations-pairs/20261123000001_kf11_transactional_idempotency.up.sql")
        and "PRIMARY KEY (tenant_scope, operation, `key`)" in read("database/migrations-pairs/20261123000001_kf11_transactional_idempotency.mysql.up.sql")
        and "tenant_scope = COALESCE(tenant_id" in read("database/migrations-pairs/20261123000001_kf11_transactional_idempotency.up.sql")
        and "tenant_scope = COALESCE(tenant_id" in read("database/migrations-pairs/20261123000001_kf11_transactional_idempotency.mysql.up.sql")
        and "PRIMARY KEY (tenant_scope, operation, `key`)" in read("database/tenant-migrations-mysql/0003_kf11_idempotency.sql"),
        "control-plane and tenant-schema migrations key receipts by the natural tenant/operation/idempotency tuple and enforce tenant-scope derivation",
    )
    add(
        "version_etag_preserves_revision_for_idempotent_conditional_replays",
        "format!(\"\\\"kr1.{revision}.{digest}\\\"\")" in cache
        and "pub fn revision_from_if_match(" in cache
        and "expected_digest" in cache
        and "idempotency gate must run before the handler's CAS" in cache
        and "revision_if_match_recovers_only_a_strong_tag_bound_to_model_and_id" in cache
        and "version_column identifier" in registry
        and "valid_binding_field(version_column)" in registry,
        "revision ETags are resource-bound and verifiable; ingress recovers the original expected revision without comparing current state before the engine replay gate; manifest version fields are bounded identifiers",
    )
    add(
        "failed_idempotent_executions_release_only_their_own_reservation",
        "fn abandon<'a>(" in idempotency
        and "self.idem.abandon(&ctx, claim).await" in engine
        and "entry.token == Some(claim.token)" in idempotency
        and "claim_token = $5 AND status = 'reserved'" in pg_idempotency
        and "claim_token = ? AND status = 'reserved'" in mysql_idempotency
        and "failed_execution_can_abandon_its_reservation_for_immediate_retry" in idempotency,
        "backend failures release only still-reserved claims owned by the exact token, without deleting a completed receipt after an ambiguous commit acknowledgement",
    )
    add(
        "resource_etag_survives_bufferless_response_paths",
        "let etag = match resource_etag" in graph
        and "let Some(bytes) = buffer else" in graph
        and "eghil_http::etag_for_revision" in graph,
        "revision-derived validators are emitted for versioned resources even when the response has no buffered body; body hashing remains bounded to buffered representations",
    )
    add(
        "source_has_native_regression_tests_for_kf11_components",
        "ingress_rejects_unsupported_api_versions_before_handler_execution" in middleware
        and "rejects_oversized_multipart_content_length_before_parsing" in ingress
        and "body_limit_rejects_oversized_multipart_before_handler_execution" in middleware
        and "rejects_duplicate_conditional_request_headers" in ingress
        and "rejects_duplicate_sensitive_query_keys_even_when_percent_encoded" in ingress
        and "rejects_deeply_nested_input_before_field_evaluation" in validation
        and "missing_and_stale_preconditions_are_distinct" in cache
        and "cursor_rejects_oversized_tokens_and_unsafe_anchor_columns" in pagination
        and "openapi_publishes_bounded_ingress_and_precondition_error_contracts" in openapi,
        "Rust unit and middleware integration tests were added; they still require native cargo execution before their results count as passed",
    )

    blockers = [
        "Rust toolchain (rustc/cargo/rustfmt) is unavailable in this execution environment. KF11 Rust unit/integration tests, formatting, Clippy and compilation have not run.",
        "No live HTTP server/proxy deployment was available. Duplicate-header behavior through the actual reverse-proxy chain, HTTP/1.1 request smuggling, chunked-body handling and connection-close behavior remain unverified.",
        "Fuzz/property testing of URI normalization, media-type parsing, query decoding, JSON parser depth and malformed framing has not run.",
        "The appointment cancellation example is wired to database-atomic compare-and-swap; every other versioned mutation route still needs a route-by-route handler/store audit to prove it consumes the injected revision.",
        "Typed response resource APIs exist, but a repository-wide route-by-route migration audit is still needed to prove every public handler excludes internal fields and secrets.",
        "PostgreSQL and MySQL source now use durable fenced reservations and same-transaction receipt completion, but cross-replica contention, lease-expiry races, crash recovery and DB failover still require live integration qualification. Exactly-once applies only to effects committed in the same database transaction; external effects must use the transactional outbox.",
        "KF10 remains NOT_ACCEPTED; KF11 cannot be release-accepted until tenant isolation, execution identity fencing and its required database proofs are accepted.",
    ]
    return {
        "schema": "eghil.kf11.ingress-source-guard.v1",
        "passed": sum(1 for _, passed, _ in checks if passed),
        "failed": sum(1 for _, passed, _ in checks if not passed),
        "total": len(checks),
        "checks": [
            {"name": name, "result": "PASS" if passed else "FAIL", "evidence": evidence}
            for name, passed, evidence in checks
        ],
        "acceptance_blockers": blockers,
        "phase_disposition": "IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED",
        "interpretation": "Static source inspection only; not native compilation, HTTP runtime proof, fuzz testing, database concurrency proof or release acceptance.",
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    result = run_checks()
    rendered = json.dumps(result, indent=2)
    if args.report:
        path = args.report if args.report.is_absolute() else ROOT / args.report
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(rendered + "\n", encoding="utf-8")
    print(
        f"KF11 ingress guard: {result['passed']}/{result['total']} passed, "
        f"{result['failed']} failed"
    )
    for check in result["checks"]:
        print(f"[{check['result']}] {check['name']}: {check['evidence']}")
    print(f"Acceptance blockers: {len(result['acceptance_blockers'])}")
    return 0 if result["failed"] == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
