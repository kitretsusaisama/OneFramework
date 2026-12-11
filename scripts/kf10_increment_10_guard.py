#!/usr/bin/env python3
"""KF10.10 trusted execution ingress source-contract guard.

This guard inspects source text only. It is not a Rust compile, SQL runtime,
cryptographic implementation audit, or live-cluster replay test.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(rel: str) -> str:
    return (ROOT / rel).read_text(encoding="utf-8")


def run_checks() -> dict:
    security = read("examples/eghil-host-demo/src/context_security.rs")
    routes = read("examples/eghil-host-demo/src/routes.rs")
    host = read("examples/eghil-host-demo/src/host.rs")
    host_lib = read("examples/eghil-host-demo/src/lib.rs")
    graph = read("examples/eghil-host-demo/src/graph_routes.rs")
    call = read("examples/eghil-host-demo/src/call.rs")
    shell = read("examples/eghil-host-demo/src/shell.rs")
    replay = read("crates/adapters/src/database/postgres/context_replay.rs")
    attestation = read("platform/eghil-context/src/attestation.rs")
    context = read("platform/eghil-context/src/lib.rs")
    worker = read("examples/eghil-host-worker/src/main.rs")
    migration = read("database/migrations-pairs/20261119000001_context_attestation_replay.up.sql")
    roles = read("database/roles.sql")

    checks: list[tuple[str, bool, str]] = []

    def add(name: str, passed: bool, evidence: str) -> None:
        checks.append((name, bool(passed), evidence))

    production_start = security.find("if production {")
    production_key_check = security.find("require_private_secret_file(SIGNING_KEY_FILE)?")
    key_fetch = security.find('secrets.fetch(&SecretRef::new("file", SIGNING_KEY_FILE))')
    add(
        "production_secret_paths_are_validated_before_secret_fetch",
        production_start >= 0 and production_key_check > production_start and key_fetch > production_key_check,
        "production checks secret file path/type/permissions before SecretProvider opens signing material",
    )
    add(
        "production_secret_files_are_bounded_private_and_non_symlink",
        "symlink_metadata" in security
        and "file_type().is_symlink()" in security
        and "mode() & 0o022" in security
        and "mode() & 0o177" in security
        and "metadata.len() > 4096" in security
        and "canonical_file.starts_with(&root)" in security,
        "secret directory is not group/world writable; files are regular, contained, <=4096 bytes and 0600-or-stricter",
    )
    add(
        "production_signer_is_loaded_only_from_protected_file",
        'SecretRef::new("file", SIGNING_KEY_FILE)' in security
        and "if !production" in security
        and "EGHIL_CONTEXT_ATTESTATION_KEY_HEX" in security
        and "using fixed development-only context attestation key" in security,
        "environment and deterministic development key fallbacks are explicitly non-production only",
    )
    add(
        "private_key_der_is_zeroed_after_key_import",
        "let issuer_result = ContextIssuer::from_pkcs8_der" in security
        and "private_key_der.fill(0);" in security,
        "temporary PKCS#8 DER buffer is cleared after the signer imports the key",
    )
    add(
        "production_replay_database_uses_separate_postgres_pool_and_platform_role",
        'SecretRef::new("file", REPLAY_DATABASE_FILE)' in security
        and "must be a PostgreSQL URL" in security
        and "postgres_url_requires_verified_tls(url)" in security
        and '"context replay database URL must set sslmode=verify-full"' in security
        and "create_pool(url, 2)" in security
        and "PgContextReplayGuard::new(replay_pool)" in security
        and "replay.startup_check().await?" in security
        and "start_replay_pruner" in security
        and "context_security.start_replay_pruner()" in host_lib
        and "pruner.abort()" in host_lib,
        "Staging/Production require a separate PostgreSQL replay URL and validate its exact database role/table privileges",
    )
    add(
        "production_verifier_rejects_process_local_replay_fallback",
        "ContextVerifier::new(" in security
        and "ContextVerifier::new_local_for_development(" in security
        and security.index("if production {") < security.index("ContextVerifier::new(")
        and "ContextReplayGuard> = replay" in security
        and "process-local; this host is not qualified for multi-replica execution" in security,
        "production selects a ClusterWideAtomic PostgreSQL replay guard; only Dev/Test use memory replay protection",
    )
    add(
        "replay_startup_probe_validates_role_insert_update_and_rollback",
        "SELECT session_user" in replay
        and "SELECT current_user" in replay
        and "SELECT pg_is_in_recovery()" in replay
        and 'session_role != "eghil_platform"' in replay
        and 'active_role != "eghil_platform"' in replay
        and "now() - interval '1 second'" in replay
        and "ON CONFLICT (issuer_id, nonce) DO UPDATE" in replay
        and "let replay_update_ok = matches!(replay_update.as_ref(), Some(Ok(Some(1))))" in replay
        and "let delete_probe_ok = delete_probe" in replay
        and "query.rows_affected() == 1" in replay
        and "tx.rollback().await" in replay,
        "startup exercises the actual expired-nonce conflict-update path under a rollback transaction",
    )
    add(
        "replay_expiry_pruner_is_supervised_bounded_and_shutdown_owned",
        "tokio::task::JoinSet" in security
        and "run_replay_prune_loop" in security
        and "Duration::from_secs(30)" in security
        and "MissedTickBehavior::Skip" in security
        and "for _ in 0..10" in security
        and "prune_expired(10_000)" in security
        and "workers.join_next().await" in security
        and "workers.spawn(run_replay_prune_loop" in security
        and "pruner.abort()" in host_lib
        and "let _ = pruner.await" in host_lib,
        "a JoinSet-owning supervisor restarts a failed bounded pruner; one pass is capped at 100k rows and host shutdown aborts/joins it",
    )
    add(
        "replay_guard_declares_cluster_wide_atomic_and_uses_atomic_upsert",
        "ContextReplayConsistency::ClusterWideAtomic" in replay
        and "ON CONFLICT (issuer_id, nonce) DO UPDATE" in replay
        and "RETURNING 1" in replay
        and "expires_at <= to_timestamp($4)" in replay,
        "nonce reservation is a single cross-replica PostgreSQL upsert with expiry-gated reuse",
    )
    add(
        "replay_table_is_platform_only_and_role_is_not_superuser_or_bypassrls",
        "FORCE ROW LEVEL SECURITY" in migration
        and "current_user = 'eghil_platform'" in migration
        and "GRANT SELECT, INSERT, UPDATE, DELETE" in migration
        and "LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS" in roles,
        "global replay relation is force-RLS restricted and the dedicated role has no RLS bypass",
    )
    add(
        "host_engine_is_boot_pinned_to_configured_context_verifier",
        "pub context_verifier: Arc<eghil_context::ContextVerifier>" in host
        and ".with_context_verifier(self.context_verifier.clone())" in host
        and "context_verifier: context_security.verifier.clone()" in host_lib,
        "production Engine receives the single verifier created by the host security bootstrap",
    )
    add(
        "dispatch_bus_pins_host_signer_and_identity_stores",
        "context_issuer: Arc<ContextIssuer>" in routes
        and "principals: Arc<dyn eghil_identity::PrincipalStore>" in routes
        and "memberships: Arc<dyn eghil_identity::MembershipStore>" in routes
        and "context_security.issuer.clone()" in host_lib
        and "principals.clone()" in host_lib
        and "memberships.clone()" in host_lib,
        "the dispatch signer and live identity authorities are fixed at application composition",
    )
    dispatch_start = routes.find("pub async fn dispatch(", routes.find("impl DispatchBus"))
    identity_check = routes.find("validate_live_execution_identity(", dispatch_start)
    sign_call = routes.find("self.context_issuer.sign_context(ctx.as_ref())?", dispatch_start)
    verify_call = routes.find("self.boot.verify_context(signed).await?", dispatch_start)
    verified_call = routes.find("dispatch_handler_verified(&handler, &verified", dispatch_start)
    add(
        "every_dispatch_rechecks_identity_then_signs_verifies_and_executes_verified",
        dispatch_start >= 0
        and dispatch_start < identity_check < sign_call < verify_call < verified_call
        and ".dispatch_handler(" not in routes,
        "final dispatch boundary no longer relies only on callers; it revalidates, signs, verifies replay and calls verified handler API",
    )
    add(
        "identity_boundary_enforces_active_principal_and_plane_tenant_rules",
        "principals.by_id(principal_id)?" in routes
        and "principal.is_valid()" in routes
        and "SecurityPlane::Tenant, None" in routes
        and "SecurityPlane::Platform, Some(_)" in routes
        and "memberships.active_for(principal_id, tenant_id)?" in routes,
        "inactive/missing principal, tenantless tenant execution, tenant-bound platform execution and missing active membership are denied",
    )
    add(
        "graph_http_rechecks_identity_before_body_buffering_and_rejects_tenant_switch",
        "credential tenant does not match the resolved host tenant" in graph
        and "require_live_execution_identity(" in graph
        and graph.find("require_live_execution_identity(") < graph.find("axum::body::to_bytes(req.into_body(), state.body_limit)"),
        "graph request checks token tenant vs host tenant and live membership before buffering the request body",
    )
    add(
        "console_and_shell_dispatch_use_shared_identity_gate",
        "require_live_execution_identity(state, plan.plane, principal, tenant)?" in call
        and "require_live_execution_identity(" in shell
        and 'expect_err("dispatch boundary rechecks membership independently")' in call,
        "CLI and shell have early rechecks and regression coverage proves the dispatch boundary independently enforces the same rule",
    )
    add(
        "context_signer_rejects_guest_or_already_verified_contexts",
        "if !context.is_builder_issued()" in attestation
        and "only a freshly resolved builder context may be host-attested" in attestation
        and "GuestSnapshot" in context
        and "VerifiedHost" in context,
        "attestor only accepts builder-origin snapshots; guest snapshots cannot be promoted or re-signed",
    )
    add(
        "worker_execution_remains_fail_closed_without_authenticated_claim_broker",
        "job execution is disabled: authenticated JobClaimBroker bootstrap is not configured" in worker
        and "JobClaimBroker" in worker,
        "no untrusted worker claim/execution path is enabled while WorkerAuthenticator and broker bootstrap remain absent",
    )

    blockers = [
        "Worker ingress is still disabled: the host does not yet bootstrap a production WorkerAuthenticator and JobClaimBroker with a tenant-scoped job-effect binding. The existing worker remains fail-closed.",
        "Execution-context replay uses a dedicated PostgreSQL eghil_platform pool and a bounded supervised expiry pruner. Key rotation/overlap and independent trust-root distribution are not implemented; operational rotation procedure and secret-manager integration remain open.",
        "Membership and principal state are re-read immediately before attestation, but this check is not atomically fenced with every protected database effect. KF05 transactional authorization/revocation fencing remains required to close the revocation race.",
        "Edge callers with tenantless contexts receive only active-principal validation; endpoint-specific edge/session authority must remain enforced by route middleware and its own live session checks.",
        "Functional tenant upload/download, multipart, search, event/outbox, idempotency, audit and other data-plane consumers remain incomplete or explicitly fail-closed from KF10.09.",
        "Staging/Production require a deployed primary PostgreSQL replay database, a eghil_platform credential, migrated replay table, protected 0600 secret files and matching signing key; no live deployment was available to qualify this.",
        "No Rust compiler, Cargo toolchain, psql or mysql client is available here. Native compilation, formatter, migration execution and cross-replica adversarial verification are not run.",
        "Repository-wide KF00/KF01 blockers and 181 architecture review warnings remain from the missing crates/build target and pre-existing policy/ownership issues.",
    ]
    return {
        "schema": "eghil.kf10.increment-10-guard.v1",
        "passed": sum(1 for _, passed, _ in checks if passed),
        "failed": sum(1 for _, passed, _ in checks if not passed),
        "total": len(checks),
        "checks": [
            {"name": name, "result": "PASS" if passed else "FAIL", "evidence": evidence}
            for name, passed, evidence in checks
        ],
        "acceptance_blockers": blockers,
        "interpretation": "Static source inspection only; not Rust compilation, cryptographic runtime proof, SQL execution, multi-replica behavior or KF10 production acceptance.",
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
        f"KF10.10 trusted ingress guard: {result['passed']}/{result['total']} passed, "
        f"{result['failed']} failed"
    )
    for check in result["checks"]:
        print(f"[{check['result']}] {check['name']}: {check['evidence']}")
    print(f"Acceptance blockers: {len(result['acceptance_blockers'])}")
    return 0 if result["failed"] == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
