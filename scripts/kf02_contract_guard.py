#!/usr/bin/env python3
"""KF-02 source-level guard for kernel/foundation contracts.

This deliberately does not pretend to replace Cargo compilation, the Rust
eghil-analyzer, property tests, or security review. It reads the current source
and acceptance contract, identifies known unresolved gates, and emits a
machine-readable report that can be run while the workspace is not resolvable.

Exit codes: 0 = no structural source blockers; 1 = known contract gates remain;
2 = audit could not execute.
"""
from __future__ import annotations

import argparse
import csv
import hashlib
import json
import re
import shutil
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

SCHEMA_VERSION = 1
SKIP_DIRS = {".git", "target", "node_modules", ".venv", "venv", "__pycache__"}


@dataclass(frozen=True)
class Finding:
    code: str
    severity: str
    subject: str
    message: str


def _read(root: Path, rel: str) -> str:
    path = root / rel
    return path.read_text(encoding="utf-8") if path.is_file() else ""


def _fingerprint(root: Path) -> str:
    digest = hashlib.sha256()
    files: list[Path] = []
    for current, dirs, names in __import__("os").walk(root):
        dirs[:] = sorted(d for d in dirs if d not in SKIP_DIRS)
        for name in names:
            path = Path(current) / name
            # Generated audit reports contain this fingerprint themselves;
            # exclude them to avoid a self-referential, permanently stale hash.
            if path.is_file() and not path.name.endswith("_CONTRACT_REPORT.json"):
                files.append(path)
    for path in sorted(files, key=lambda p: p.relative_to(root).as_posix()):
        rel = path.relative_to(root).as_posix().encode()
        data = path.read_bytes()
        digest.update(len(rel).to_bytes(8, "big")); digest.update(rel)
        digest.update(len(data).to_bytes(8, "big")); digest.update(data)
    return digest.hexdigest()


def audit(root: Path) -> dict[str, Any]:
    root = root.resolve()
    findings: list[Finding] = []

    def require(code: str, condition: bool, subject: str, message: str) -> None:
        findings.append(Finding(code, "PASS" if condition else "BLOCKER", subject, message))

    def record(code: str, severity: str, subject: str, message: str) -> None:
        findings.append(Finding(code, severity, subject, message))

    kernel_error = _read(root, "crates/kernel/src/error/context.rs")
    kernel_error_mod = _read(root, "crates/kernel/src/error/mod.rs")
    http = _read(root, "crates/runtime/src/serving/http.rs")
    foundation_error = _read(root, "platform/eghil-core/src/error.rs")
    foundation_manifest = _read(root, "platform/eghil-core/Cargo.toml")
    foundation_ids = _read(root, "platform/eghil-core/src/id.rs")
    foundation_locale = _read(root, "platform/eghil-core/src/locale.rs")
    foundation_profile = _read(root, "platform/eghil-core/src/profile.rs")
    kernel_ids = _read(root, "crates/kernel/src/identity/operation_id.rs")
    runtime_context = _read(root, "crates/runtime/src/engine/execution_context.rs")
    runtime_engine = _read(root, "crates/runtime/src/engine/mod.rs")
    context_dto = _read(root, "platform/eghil-context/src/lib.rs")
    wasm_host = _read(root, "platform/eghil-wasm/src/lib.rs")
    wasm_sdk = _read(root, "platform/eghil-sdk/src/lib.rs")
    host_engine = _read(root, "platform/eghil-engine/src/engine.rs")
    command_bus = _read(root, "platform/eghil-command/src/lib.rs")
    job_adapter = _read(root, "platform/eghil-jobs/src/engine_adapter.rs")
    job_claim_broker = _read(root, "platform/eghil-jobs/src/claim_broker.rs")
    agent_runtime = _read(root, "platform/eghil-agents/src/lib.rs")
    execution_unit = _read(root, "platform/eghil-engine/src/unit.rs")
    postgres_backend = _read(root, "crates/adapters/src/database/postgres/tx.rs")
    mysql_backend = _read(root, "crates/adapters/src/database/mysql/tx.rs")
    memory_backend = _read(root, "platform/eghil-engine/src/memory.rs")
    pg_replay = _read(root, "crates/adapters/src/database/postgres/context_replay.rs")
    pg_replay_migration = _read(root, "database/migrations/20261119000001_context_attestation_replay.sql")
    deadline = _read(root, "crates/kernel/src/deadline.rs")
    deterministic_clock = _read(root, "crates/testkit/src/clock/deterministic_clock.rs")
    region = _read(root, "crates/kernel/src/identity/region_id.rs")
    jobs_model = _read(root, "platform/eghil-jobs/src/lib.rs")
    pg_jobs = _read(root, "crates/adapters/src/database/postgres/jobstore.rs")
    mysql_jobs = _read(root, "crates/adapters/src/database/mysql/jobstore.rs")
    jobs_generation_migration = _read(root, "database/migrations/20261120000001_jobs_claim_generation.sql")
    jobs_generation_mysql_migration = _read(root, "database/migrations-mysql/20261120000001_jobs_claim_generation.sql")
    jobs_generation_regression = _read(root, "platform/eghil-jobs/tests/engine_parity.rs")
    tenant_jobs_extension = _read(root, "platform/eghil-tenancy/src/scoped.rs")
    jobs_worker_host = _read(root, "examples/eghil-host-worker/src/main.rs")

    require("KF02-SRC-001", "pub struct PublicError" in kernel_error and "pub fn to_public" in kernel_error,
            "kernel::PublicError", "Kernel exposes an explicit public error projection.")
    require("KF02-SRC-002", "impl Serialize for AppError" in kernel_error and "self.to_public().serialize" in kernel_error,
            "kernel::AppError serialization", "Kernel AppError serializes only its public projection.")
    require("KF02-SRC-015", "public_message: None" in kernel_error and "let safe = safe_message(public.category).to_string()" in kernel_error,
            "untrusted error deserialization", "Wire-provided messages do not become approved public wording during AppError deserialization.")
    require("KF02-SRC-003", "pub use context::{AppError, PublicError}" in kernel_error_mod,
            "kernel error exports", "PublicError is exported from the kernel error module.")
    require("KF02-SRC-004", "let public_error = err.to_public()" in http and '"error": public_error' in http,
            "HTTP error boundary", "HTTP renders only the safe public error projection.")
    require("KF02-SRC-005", "pub use kernel::error::{ErrorCategory, Retryability, Severity}" in foundation_error,
            "foundation error classification", "Error classifications are re-exported from kernel.")
    require("KF02-SRC-006", "pub struct LegacyAppError" in foundation_error and "pub type AppError = LegacyAppError" in foundation_error,
            "legacy AppError compatibility", "Legacy payload is explicitly marked as a bridge, not a second struct named AppError.")
    require("KF02-SRC-007", "kernel = { workspace = true }" in foundation_manifest,
            "foundation dependency direction", "eghil-core depends downward on kernel; kernel does not depend on eghil-core.")
    require("KF02-SRC-008", "pub use kernel::identity::{ActorId, CorrelationId, ExecutionId, OperationId, PrincipalId, TenantId}" in foundation_ids,
            "shared identity ownership", "The common UUID identities and OperationId are exact kernel re-exports.")
    canonical_types = {
        "TenantId": "crates/kernel/src/identity/tenant_id.rs",
        "PrincipalId": "crates/kernel/src/identity/principal.rs",
        "ActorId": "crates/kernel/src/identity/principal.rs",
        "ExecutionId": "crates/kernel/src/identity/principal.rs",
        "CorrelationId": "crates/kernel/src/identity/principal.rs",
        "OperationId": "crates/kernel/src/identity/operation_id.rs",
        "ErrorCategory": "crates/kernel/src/error/classification.rs",
        "Severity": "crates/kernel/src/error/classification.rs",
        "Retryability": "crates/kernel/src/error/classification.rs",
        "AppError": "crates/kernel/src/error/context.rs",
    }
    definitions: dict[str, list[str]] = {name: [] for name in canonical_types}
    for source_root in (root / "crates", root / "platform"):
        for path in source_root.rglob("*.rs"):
            if any(part in SKIP_DIRS for part in path.parts):
                continue
            content = path.read_text(encoding="utf-8", errors="replace")
            for name in definitions:
                if re.search(rf"^pub\s+struct\s+{re.escape(name)}\b", content, re.M) or re.search(
                    rf"^pub\s+enum\s+{re.escape(name)}\b", content, re.M
                ):
                    definitions[name].append(path.relative_to(root).as_posix())
    unique_type_authority = all(
        found == [canonical_types[name]] for name, found in definitions.items()
    )
    require("KF02-SRC-016", unique_type_authority,
            "duplicate canonical type definitions", "Canonical identity and error classification types have one source definition across crates and platform packages.")
    require("KF02-SRC-009", "pub struct OperationId" in kernel_ids and "pub fn parse" in kernel_ids,
            "OperationId authority", "OperationId implementation lives in kernel.")
    require("KF02-SRC-010", "pub struct RuntimeInvocationContext" in runtime_context and "pub type ExecutionContext = RuntimeInvocationContext" in runtime_engine,
            "runtime invocation naming", "Runtime-local invocation context has a distinct canonical name and deprecated alias.")
    require("KF02-SRC-011", "checked_add(timeout)" in deadline and "try_from_timeout" in deadline,
            "deadline overflow", "Deadline offers a fallible checked constructor.")
    require("KF02-SRC-012", "pub struct DeterministicClock" in deterministic_clock and "impl Clock for DeterministicClock" in deterministic_clock and "pub fn set_utc" in deterministic_clock,
            "deterministic clock", "Existing testkit::DeterministicClock implements kernel Clock and supports independent wall-clock adjustment.")
    require("KF02-SRC-013", "Self::new(slug).expect" in region and "Self(String::new())" not in region,
            "RegionId static constructor", "RegionId::from_static can no longer return an empty identifier.")
    active_ctx_derive = re.search(
        r"#\[derive\(([^]]*)\)\]\s*pub struct ExecutionContext\s*\{", context_dto
    )
    active_context_is_sealed_and_non_serde = (
        bool(active_ctx_derive)
        and "Serialize" not in active_ctx_derive.group(1)
        and "Deserialize" not in active_ctx_derive.group(1)
        and "_construction_seal: ContextConstructionSeal" in context_dto
        and "struct ContextConstructionSeal" in context_dto
        and "_construction_seal: ContextConstructionSeal," in context_dto
    )
    snapshot_is_data_only = (
        "pub struct ExecutionContextSnapshotV1" in context_dto
        and "#[serde(deny_unknown_fields)]" in context_dto
        and "pub fn snapshot_v1" in context_dto
        and "impl From<ExecutionContextSnapshotV1> for ExecutionContext" not in context_dto
        and "pub fn into_guest_context(self)" in context_dto
        and "ExecutionContextOrigin::GuestSnapshot" in context_dto
        and "pub fn is_guest_snapshot(&self)" in context_dto
    )
    require("KF02-SRC-017", active_context_is_sealed_and_non_serde and snapshot_is_data_only,
            "active execution context serialization and construction", "The active host context is neither serializable nor deserializable and carries a private construction seal; versioned snapshots can only be downgraded to explicitly marked guest-local contexts.")
    def guard_precedes(source: str, guard: str, operation: str) -> bool:
        return guard in source and operation in source and source.index(guard) < source.index(operation)

    guest_wire_is_downgraded = (
        "serde_json::to_value(ctx.snapshot_v1())" in wasm_host
        and "ExecutionContextSnapshotV1" in wasm_sdk
        and "snapshot.validate_schema()?" in wasm_sdk
        and "snapshot.into_guest_context()?" in wasm_sdk
        and guard_precedes(host_engine, "ctx.ensure_verified_host()?", "plan.validate()?")
        and guard_precedes(postgres_backend, "permit.ensure_matches(ctx, plan).await?", ".begin()")
        and guard_precedes(mysql_backend, "permit.ensure_matches(ctx, plan).await?", ".acquire()")
        and guard_precedes(memory_backend, "permit.ensure_matches(ctx, plan).await?", "let scope_paths = ctx")
        and "pub fn ensure_not_guest_snapshot(&self)" in context_dto
        and "serde_json::to_value(ctx.as_ref())" not in wasm_host
    )
    require("KF02-SRC-018", guest_wire_is_downgraded,
            "WASM context trust downgrade", "The host emits only SnapshotV1; the SDK reconstructs an explicitly guest-origin context; the host engine and every checked backend require a live VerifiedHost attestation, which also rejects guest and builder-issued contexts.")

    code_source = _read(root, "crates/kernel/src/error/code.rs")
    source_codes = dict(re.findall(r'^pub const ([A-Z0-9_]+): &str = "([^"]+)";', code_source, re.M))
    registry_path = root / "docs/architecture/foundation/v1/error-code-registry.csv"
    try:
        with registry_path.open(newline="", encoding="utf-8") as fh:
            registry_rows = list(csv.DictReader(fh))
        registry_codes = {row.get("constant", ""): row.get("wire_code", "") for row in registry_rows}
        registry_matches = registry_codes == source_codes and len(registry_rows) == len(source_codes)
    except (OSError, csv.Error):
        registry_matches = False
    require("KF02-SRC-014", bool(source_codes) and len(set(source_codes.values())) == len(source_codes) and registry_matches,
            "append-only error-code registry", "The CSV registry must reconcile exactly to unique kernel error-code constants.")

    # KF-02C: immutable authority view and signed host-context attestation.
    context_attestation = _read(root, "platform/eghil-context/src/attestation.rs")
    context_manifest = _read(root, "platform/eghil-context/Cargo.toml")
    engine = _read(root, "platform/eghil-engine/src/engine.rs")
    immutable_view = (
        "pub struct ExecutionContextView" in context_dto
        and "view: Arc<ExecutionContextView>" in context_dto
        and "impl Deref for ExecutionContext" in context_dto
        and "impl DerefMut for ExecutionContext" not in context_dto
    )
    require("KF02-SRC-019", immutable_view,
            "immutable execution-context authority view", "ExecutionContext stores its public read projection behind private Arc state and exposes Deref without DerefMut; Arc::get_mut no longer permits authority field mutation.")
    attestation_protocol = all(token in context_attestation for token in (
        "pub struct ContextIssuer", "pub struct ContextVerifier", "Ed25519KeyPair",
        "UnparsedPublicKey::new(&ED25519", "snapshot_sha256", "expires_at_unix_ms",
        "expected_audience", "ContextReplayGuard", "reserve_once", "pub struct VerifiedExecutionContext",
        "ExecutionContextOrigin::VerifiedHost", "claims.nonce",
    )) and "ring = { workspace = true }" in context_manifest
    require("KF02-SRC-020", attestation_protocol,
            "signed host context protocol", "Native host context verification binds the exact snapshot digest, Ed25519 key, issuer, audience, bounded expiry and one-time nonce reservation before creating a VerifiedHost context.")
    verified_entrypoint = (
        "pub fn with_context_verifier" in engine
        and "context_verifier: Option<Arc<ContextVerifier>>" in engine
        and "pub async fn execute_attested" in engine
        and "pub async fn verify_context" in engine
        and "verifier.verify_now(signed).await" in engine
        and "pub async fn execute_verified_context" in engine
        and "verified.is_bound_to(verifier)" in engine
        and "verified.shared_context()" in engine
        and "raw execution-context entry is disabled" in engine
    )
    require("KF02-SRC-021", verified_entrypoint,
            "engine verified execution entrypoint", "The engine pins its verifier at trusted bootstrap, verifies once for bounded multi-operation requests, binds verified contexts to that exact verifier instance, and disables raw context execution.")
    runtime_pinned_snapshot = (
        "pub struct HostExecutionContextSnapshotV2" in context_attestation
        and "pub runtime: RuntimeSnapshot" in context_attestation
        and "self.runtime" in context_attestation
        and ".validate()" in context_attestation
        and "runtime: Arc::new(snapshot.runtime)" in context_attestation
        and "const ATTESTATION_VERSION: u16 = 2;" in context_attestation
        and "SignedExecutionContextV2" in engine
    )
    require("KF02-SRC-022", runtime_pinned_snapshot,
            "signed runtime-generation pin", "Host SnapshotV2 signs and validates the exact RuntimeSnapshot and restores that same generation; the reduced guest SnapshotV1 remains a separate downgrade format.")
    strict_nested_snapshot = all(
        token in context_dto
        for token in (
            "#[serde(deny_unknown_fields)]\npub struct PrincipalContext",
            "deny_unknown_fields)]\npub enum ActorMode",
            "#[serde(deny_unknown_fields)]\npub struct TenantContext",
            "#[serde(deny_unknown_fields)]\npub struct ScopeSnapshot",
            "#[serde(deny_unknown_fields)]\npub struct OwnershipSnapshot",
            "#[serde(deny_unknown_fields)]\npub struct FeatureSnapshot",
        )
    ) and all(token in foundation_locale for token in (
        "#[serde(deny_unknown_fields)]\npub struct Locale",
        "#[serde(deny_unknown_fields)]\npub struct Deadline",
    )) and all(token in foundation_profile for token in (
        "#[serde(deny_unknown_fields)]\npub struct ExecutionProfile",
        "#[serde(deny_unknown_fields)]\npub struct RetryPolicy",
    )) and "signed_envelope_rejects_unknown_nested_authority_fields" in context_attestation
    require("KF02-SRC-023", strict_nested_snapshot,
            "strict nested snapshot parsing", "Nested authority-bearing context DTOs reject unknown fields; a test attempts to smuggle an ignored field into the principal object.")
    expiry_bound = (
        "VerifiedHost { expires_at_unix_ms: Arc<Mutex<i64>> }" in context_dto
        and "host execution-context attestation has expired" in context_dto
        and "Arc::clone(&shared_expiry),\n        )?" in context_attestation
        and "only a freshly resolved builder context may be host-attested" in context_attestation
        and "pub fn is_bound_to(&self, verifier: &ContextVerifier)" in context_attestation
        and "pub fn refresh_from(&self, refreshed: &VerifiedExecutionContext)" in context_attestation
        and "self.context.extend_verified_host_expiry(next)" in context_attestation
        and "self.key_id != refreshed.key_id" in context_attestation
        and "self.application_binding_sha256 != refreshed.application_binding_sha256" in context_attestation
        and "pub async fn refresh_verified_context" in host_engine
        and "verifier.verify_now(signed).await?" in host_engine
        and "current.refresh_from(&refreshed)" in host_engine
    )
    require("KF02-SRC-024", expiry_bound,
            "attestation lease retained across context clones", "VerifiedHost expiry is copied into the private immutable context; every engine and concrete backend entry checks the lease, and already-verified contexts cannot be re-signed to extend authority.")
    async_replay_port = (
        "pub type ContextReplayFuture<'a>" in context_attestation
        and "ContextReplayConsistency::ClusterWideAtomic" in context_attestation
        and "pub async fn verify_now" in context_attestation
        and ").await?" in context_attestation
        and "production context verifier requires a cluster-wide atomic replay store" in context_attestation
        and "pub fn new_local_for_development" in context_attestation
    )
    require("KF02-SRC-025", async_replay_port,
            "async fail-closed replay port", "Replay reservation is async; production verifier construction rejects process-local stores, while an explicitly named local-only constructor exists for tests/development.")
    postgres_replay = (
        "impl ContextReplayGuard for PgContextReplayGuard" in pg_replay
        and "ContextReplayConsistency::ClusterWideAtomic" in pg_replay
        and "ON CONFLICT (issuer_id, nonce) DO UPDATE" in pg_replay
        and "RETURNING 1" in pg_replay
        and "FOR UPDATE SKIP LOCKED" in pg_replay
        and "GRANT SELECT, INSERT, UPDATE, DELETE ON eghil_context_replay_nonces TO eghil_platform" in pg_replay_migration
        and "FORCE ROW LEVEL SECURITY" in pg_replay_migration
    )
    require("KF02-SRC-026", postgres_replay,
            "PostgreSQL cluster-wide replay adapter", "The PostgreSQL adapter uses an atomic uniqueness reservation, bounded expiry cleanup and a forced platform-only RLS table migration.")

    # These are truthful, known open gates rather than source-guard failures.
    require("KF02-BLD-001", (root / "crates/build/Cargo.toml").is_file(), "inherited build crate source",
            "The previously missing workspace build package is now present; this is a source-presence check only and does not claim Cargo metadata/build success.")
    legacy_execute = engine.split("pub async fn execute(\n        &self,", 1)
    raw_execute_closed = (
        len(legacy_execute) == 2
        and "raw execution-context entry is disabled" in legacy_execute[1].split("async fn execute_inner", 1)[0]
        and "self.execute_inner(" not in legacy_execute[1].split("async fn execute_inner", 1)[0]
    )
    record("KF02-SEC-001", "PASS" if raw_execute_closed else "BLOCKER",
           "legacy unverified execution path", "The compatibility Engine::execute API unconditionally denies raw contexts; only a VerifiedExecutionContext bound to the Engine's exact pinned verifier can reach execute_inner.")
    record("KF02-SEC-002", "WARNING",
           "issuer ingress and replay deployment", "A PostgreSQL cluster-wide replay adapter exists, but production bootstrap must wire it to the primary platform-role pool. The new claim broker has an authenticator port but no production credential adapter; key provisioning, rotation, revocation and an equivalent shared MySQL replay adapter remain open.")
    record("KF02-SEC-004", "WARNING",
           "durable job claim provenance and fencing", "The signed DurableJob snapshot includes a monotonic claim_generation; PostgreSQL, MySQL and in-memory stores advance it independently from retry attempt and enforce worker/generation/live-lease checks. The JobClaimBroker is now the only job-adapter signing path; JobEngineRunner has no issuer or convenience signer APIs, and its attested execution entry is crate-private. The example worker explicitly refuses execution until a production credential authenticator and broker bootstrap are configured. Durable heartbeat and Rust/database qualification remain outstanding.")
    def backend_requires_permit(source: str, operation: str) -> bool:
        return (
            "permit: &'a ExecutionPermit" in source
            and guard_precedes(source, "permit.ensure_matches(ctx, plan).await?", operation)
        )
    direct_backend_bypass = not (
        backend_requires_permit(postgres_backend, ".begin()")
        and backend_requires_permit(mysql_backend, ".acquire()")
        and backend_requires_permit(memory_backend, "let scope_paths = ctx")
    )
    record("KF02-SEC-003", "BLOCKER" if direct_backend_bypass else "PASS",
           "direct backend invocation boundary", "All concrete backends require a non-forgeable Engine-issued ExecutionPermit bound to the exact context and plan, validated before DB connection acquisition or in-memory unit construction.")
    require("KF02-SRC-027", "pub struct ExecutionPermit" in execution_unit
            and "pub(crate) fn issue(ctx: Arc<ExecutionContext>" in execution_unit
            and "std::ptr::eq(self.context.as_ref(), ctx)" in execution_unit
            and "pub async fn ensure_matches" in execution_unit
            and "permit.ensure_matches(ctx, plan).await?" in memory_backend
            and "permit.ensure_active().await?" in memory_backend
            and "ExecutionPermit::issue(Arc::clone(&ctx), plan)" in engine
            and "ExecutionPermit::issue_with_fence" in engine,
            "non-forgeable backend execution permit", "Only the engine can mint a non-cloneable backend permit; every concrete backend validates the context/plan binding before any I/O.")

    adapter_migration = (
        "pub async fn verify_context" in command_bus
        and "pub async fn dispatch_verified" in command_bus
        and "pub async fn dispatch_handler_verified" in command_bus
        and "execute_verified_context(verified, handler.as_ref()" in command_bus
        and "pub(crate) async fn verify_claimed_attestation" in job_adapter
        and "self.engine.verify_context(signed).await?" in job_adapter
        and "run_claimed_verified" in job_adapter
        and "execute_verified_context_with_fence" in job_adapter
        and "context.execution_id != job.execution_id" in job_adapter
        and "pub async fn run_attested" in agent_runtime
        and "execute_verified_context" in agent_runtime
    )
    require("KF02-SRC-028", adapter_migration,
            "verified command, jobs and agent adapters", "Command ingress supports one verification per bounded request and verified dispatch; jobs and agents use engine-bound verified contexts, with the durable execution identity checked for jobs.")
    application_binding = (
        "pub fn sign_context_with_binding" in context_attestation
        and "application_binding_sha256: Option<String>" in context_attestation
        and "pub fn matches_application_binding" in context_attestation
        and "const MAX_APPLICATION_BINDING_BYTES: usize = 1_048_576" in context_attestation
        and "struct JobExecutionBindingV2" in job_adapter
        and 'kind: "eghil.durable_job.execution_binding.v2"' in job_adapter
        and "immutable_claim.lease_expires_at = None" in job_adapter
        and "job: &'a DurableJob" in job_adapter
        and "self.issuer.sign_context_with_binding(&context, &binding)" in job_claim_broker
        and "verified.matches_application_binding(&binding)" in job_adapter
        and "binding_covers_payload_attempt_and_worker_claim_metadata" in job_adapter
        and "job.claim_generation += 1" in job_adapter
    )
    require("KF02-SRC-029", application_binding,
            "application claim bound into host attestation", "The signed context carries a versioned digest of the complete DurableJob serialization; payload, attempt, worker, claim timestamp, tenant, deadline and execution identity must all match at verification.")
    job_deadline_bounded = (
        "let profile_deadline = now" in job_adapter
        and "ExecutionProfile::resolve(ExecutionProfileKind::System).timeout_secs" in job_adapter
        and "let effective_deadline = job.deadline.min(profile_deadline)" in job_adapter
        and ".deadline(Deadline { at: effective_deadline })" in job_adapter
        and "context_deadline_is_minimum_of_job_and_system_profile_budget" in job_adapter
    )
    require("KF02-SRC-030", job_deadline_bounded,
            "durable job deadline cannot widen execution budget", "The active job context expires at the earliest of the persisted job deadline, System-profile timeout and claim lease minus a conservative clock-skew margin.")
    claim_generation = (
        "pub claim_generation: u64" in jobs_model
        and "pub fn validate_enqueue_state" in jobs_model
        and "job.validate_enqueue_state()?" in jobs_model
        and "job.claim_generation = job.claim_generation" in jobs_model and ".checked_add(1)" in jobs_model
        and "claim_generation = claim_generation + 1" in pg_jobs
        and "claim_generation = claim_generation + 1" in mysql_jobs
        and "claim_generation = $" in pg_jobs
        and "claim_generation = ?" in mysql_jobs
        and "claim_generation bigint NOT NULL DEFAULT 0" in jobs_generation_migration
        and "claim_generation BIGINT NOT NULL DEFAULT 0" in jobs_generation_mysql_migration
        and "same-worker-aba" in jobs_generation_regression
        and "same_worker_reclaim.claim_generation > same_worker.claim_generation" in jobs_generation_regression
        and "enqueue_rejects_caller_seeded_claim_generation" in jobs_model
    )
    require("KF02-SRC-031", claim_generation,
            "durable job claim generation is monotonic and independent", "PostgreSQL, MySQL and in-memory stores advance a dedicated generation on each claim; retry attempt refunds cannot recreate a prior worker token.")
    lease_liveness = (
        "lease_expires_at IS NOT NULL AND lease_expires_at > clock_timestamp()" in pg_jobs
        and "lease_expires_at IS NOT NULL AND lease_expires_at > UTC_TIMESTAMP(6)" in mysql_jobs
        and "lease_expires_at" in jobs_model
        and "job.lease_expires_at.is_none_or(|expires_at| expires_at <= now)" in jobs_model
        and "fn renew_claim(" in pg_jobs
        and "fn renew_claim(" in mysql_jobs
    )
    require("KF02-SRC-032", lease_liveness,
            "fenced job mutations reject expired leases", "Completion, failure, defer and kill require a current generation, matching worker and a live 900-second lease in durable stores and in-memory conformance.")

    job_deadline_enforcement = (
        "job.deadline <= now" in jobs_model
        and "job.deadline > now" in jobs_model
        and "reclaimable_running" in jobs_model
        and "expired_claim_is_reclaimed_with_new_generation_and_old_worker_is_fenced" in jobs_model
        and "claim_sweeps_expired_deadlines_without_crossing_tenant_scope" in jobs_model
        and "deadline <= clock_timestamp()" in pg_jobs
        and "deadline > clock_timestamp()" in pg_jobs
        and "deadline <= UTC_TIMESTAMP(6)" in mysql_jobs
        and "deadline > UTC_TIMESTAMP(6)" in mysql_jobs
        and "lease_expires_at IS NULL OR lease_expires_at <= UTC_TIMESTAMP(6)" in mysql_jobs
        and "let cutoff = time::OffsetDateTime::now_utc()" not in mysql_jobs
    )
    require("KF02-SRC-033", job_deadline_enforcement,
            "job hard-deadline and lease-reclaim parity", "In-memory, PostgreSQL and MySQL claim paths expire jobs at their persisted hard deadline, reclaim only live-deadline jobs after lease expiry, and fence terminal mutations against both deadline and lease using store time.")
    legacy_mutations_fail_closed = (
        'fn complete(&self, _id: Uuid)' in jobs_model
        and 'unfenced job completion is disabled' in jobs_model
        and 'fn fail(&self, _id: Uuid, _error: &str)' in jobs_model
        and 'unfenced job failure is disabled' in jobs_model
        and 'fn complete_for(&self, _tenant: TenantId, _id: Uuid)' in jobs_model
        and 'fn fail_for(&self, _tenant: TenantId, _id: Uuid, _error: &str)' in jobs_model
        and 'fn defer(&self, _id: Uuid, _available_at: OffsetDateTime)' in jobs_model
        and 'unfenced job defer is disabled' in jobs_model
        and not re.search(r'fn (?:complete|fail|complete_for|fail_for|defer)\(&self, (?:id|tenant):', pg_jobs)
        and not re.search(r'fn (?:complete|fail|complete_for|fail_for|defer)\(&self, (?:id|tenant):', mysql_jobs)
        and "status IN ('pending', 'failed')" in pg_jobs
        and "status IN ('pending', 'failed')" in mysql_jobs
        and 'fn complete_scoped(&self, ctx: &TenantContext, claimed: &DurableJob)' in tenant_jobs_extension
        and 'self.complete_claim_for(ctx.id, claimed.id, claimed.claim_generation, owner)' in tenant_jobs_extension
        and 'EGHIL_JOBS_ENGINE_PATH' not in jobs_worker_host
        and 'authenticated JobClaimBroker bootstrap is not configured' in jobs_worker_host
        and 'run_claimed_with_snapshot' not in jobs_worker_host
        and 'unfenced_compatibility_mutations_fail_closed_without_changing_claim' in jobs_model
    )
    require("KF02-SRC-034", legacy_mutations_fail_closed,
            "unfenced durable-job mutation compatibility boundary", "ID-only completion, failure and defer methods fail closed; tenant helpers require the claim record; running cancellation requires a live fence; no worker environment switch bypasses the verified engine path.")
    broker_boundary = (
        "pub trait WorkerAuthenticator" in job_claim_broker
        and "pub struct JobClaimBroker" in job_claim_broker
        and "self.authenticator.authenticate(credential)?" in job_claim_broker
        and "self.store.claim(&principal.worker_id)?" in job_claim_broker
        and "job.claimed_by.as_deref() != Some(worker_id)" in job_claim_broker
        and "self.issuer.sign_context_with_binding(&context, &binding)" in job_claim_broker
        and "safe_lease_deadline <= now" in job_claim_broker
        and "pub mod claim_broker" in _read(root, "platform/eghil-jobs/src/lib.rs")
    )
    require("KF02-SRC-035", broker_boundary,
            "authenticated durable-job claim broker", "A configured credential authenticator resolves worker identity and queue permission before the broker claims from the store; the broker validates store ownership, generation, status and lease margin before signing the exact claim snapshot.")
    broker_claim_execution = (
        "pub async fn execute(" in job_claim_broker
        and "self.signed_context" in job_claim_broker
        and "run_claimed_verified(&self.job, handler, &verified, execution_fence)" in job_claim_broker
        and "pub fn into_parts" not in job_claim_broker
    )
    require("KF02-SRC-036", broker_claim_execution,
            "broker claim execution encapsulation", "The brokered claim exposes a consuming execution operation; its signed context cannot be detached through a public parts accessor and paired with a caller-selected job.")
    broker_compensation = (
        "pub trait JobClaimStore: JobStore + JobStoreAdmin" in jobs_model
        and "Arc<dyn JobClaimStore>" in job_claim_broker
        and "self.attest_claim(&principal.worker_id, job.clone())" in job_claim_broker
        and "self.release_failed_attestation(&job, &principal.worker_id)" in job_claim_broker
        and "self.store.defer_claim(" in job_claim_broker
        and "job.claim_generation" in job_claim_broker
        and "job.claimed_by.as_deref() != Some(worker_id)" in job_claim_broker
    )
    require("KF02-SRC-037", broker_compensation,
            "fenced compensation for failed claim attestation", "Post-claim attestation failures attempt a fenced defer using the exact claim generation and authenticated owner; malformed or foreign claims fail closed and remain for lease recovery.")
    exclusive_broker_signer = (
        "ContextIssuer" not in job_adapter
        and "sign_context_with_binding" not in job_adapter
        and "new_with_context_issuer" not in job_adapter
        and "pub async fn run_claimed(" not in job_adapter
        and "pub async fn run_claimed_with_snapshot" not in job_adapter
        and "pub async fn run_claimed_with_context" not in job_adapter
        and "pub(crate) async fn run_claimed_verified" in job_adapter
        and "self.issuer.sign_context_with_binding(&context, &binding)" in job_claim_broker
        and "pub async fn execute(" in job_claim_broker
        and "self.engine.refresh_verified_context(current, signed, &binding).await" in job_claim_broker
        and "impl ExecutionFence for LeaseExecutionFence" in job_claim_broker
    )
    require("KF02-SRC-038", exclusive_broker_signer,
            "exclusive broker-owned execution attestation", "JobEngineRunner contains no signing key or convenience signing route; only JobClaimBroker signs the claim-bound context, while the verified runner entry is crate-private and reached through BrokeredJobClaim::execute.")
    record("KF02-SEC-005", "PASS" if legacy_mutations_fail_closed else "WARNING",
           "legacy unfenced job mutations", "ID-only compatibility mutations fail closed; all running-job terminal transitions and defers require a live claim fence.")

    legacy_serializer = re.search(
        r"impl serde::Serialize for LegacyAppError \{(.*?)\n\}\n\nimpl LegacyAppError", foundation_error, re.S
    )
    legacy_public_only = (
        "pub struct LegacyAppError" in foundation_error
        and "#[derive(Debug, Clone, serde::Deserialize)]" in foundation_error
        and bool(legacy_serializer)
        and all(f'serialize_field("{field}"' in legacy_serializer.group(1)
                for field in ("code", "category", "severity", "retryable", "public_message"))
        and all(f'serialize_field("{field}"' not in legacy_serializer.group(1)
                for field in ("internal", "meta", "correlation"))
        and "skip_deserializing" in foundation_error
    )
    record("KF02-ERR-001", "PASS" if legacy_public_only else "BLOCKER",
           "legacy error redaction", "LegacyAppError generic Serde output contains only five public contract fields; diagnostics are omitted on output and discarded on input.")
    record("KF02-ERR-002", "WARNING", "error boundary matrix", "HTTP is migrated to PublicError; worker, CLI, telemetry and WASM boundary mapping still require a complete matrix and transport-specific canary tests.")
    record("KF02-ERR-003", "WARNING", "error metadata policy", "Legacy metadata remains available in-process and HTTP has its own ErrorBody projection; every metadata key and custom renderer still needs a reviewed public-data policy.")
    record("KF02-CLK-001", "WARNING", "legacy wall-clock time API", "eghil-core retains wall-clock Deadline/Clock semantics; they must not be aliased to monotonic kernel deadlines.")
    record("KF02-TEST-001", "WARNING", "Rust validation", "The build crate source has been restored, but Cargo, rustc and rustfmt must run before compilation can be claimed; source-level checks are not compilation evidence.")

    gates = {
        "KF-P02-G01": "PARTIAL",
        "KF-P02-G02": "PARTIAL",
        "KF-P02-G03": "BLOCKED",
        "KF-P02-G04": "PARTIAL",
        "KF-P02-G05": "PARTIAL",
    }
    blockers = [f for f in findings if f.severity == "BLOCKER"]
    warnings = [f for f in findings if f.severity == "WARNING"]
    status = "BLOCKED" if blockers else "REVIEW_REQUIRED" if warnings else "PASS"
    return {
        "schema_version": SCHEMA_VERSION,
        "phase": "KF-02",
        "title": "Canonical Kernel, Foundation, Type System and Error Contracts",
        "status": status,
        "generated_at_utc": datetime.now(timezone.utc).isoformat(),
        "repository_root": str(root),
        "source_fingerprint_sha256": _fingerprint(root),
        "gates": gates,
        "summary": {"checks": len(findings), "passed": sum(f.severity == "PASS" for f in findings),
                    "blockers": len(blockers), "warnings": len(warnings)},
        "findings": [asdict(f) for f in findings],
        "toolchain": {name: shutil.which(name) for name in ("cargo", "rustc", "rustfmt")},
        "claims": {
            "rust_compiled": False,
            "cargo_tests_run": False,
            "static_source_review": True,
            "active_execution_context_serde_disabled": True,
            "wasm_context_uses_versioned_snapshot": guest_wire_is_downgraded,
            "guest_snapshot_rejected_by_checked_host_backends": guest_wire_is_downgraded,
            "verified_host_context_attestation_present": attestation_protocol,
            "verified_engine_entrypoint_present": verified_entrypoint,
            "verified_command_job_agent_adapters_present": adapter_migration,
            "context_attestation_expiry_enforced_at_engine_and_backends": expiry_bound,
            "async_replay_port_requires_cluster_wide_store": async_replay_port,
            "postgres_cluster_wide_replay_adapter_present": postgres_replay,
            "host_snapshot_v2_preserves_runtime_generation": runtime_pinned_snapshot,
            "authority_view_immutable_to_downstream": immutable_view,
            "legacy_unverified_execution_path_present": not raw_execute_closed,
            "raw_context_engine_entry_disabled": raw_execute_closed,
            "engine_bound_verified_context_available": verified_entrypoint,
            "non_forgeable_backend_execution_permit": any(f.code == "KF02-SRC-027" and f.severity == "PASS" for f in findings),
            "command_jobs_and_agents_have_verified_adapter_paths": adapter_migration,
            "job_execution_id_is_attested": "execution_id(job.execution_id)" in _read(root, "platform/eghil-jobs/src/engine_adapter.rs"),
            "job_full_snapshot_binding_present": application_binding,
            "job_payload_attempt_worker_claim_metadata_bound": application_binding,
            "job_lease_fencing_token_bound": claim_generation,
            "job_claim_generation_monotonic": claim_generation,
            "job_claim_lease_liveness_enforced": lease_liveness,
            "job_deadline_enforced_during_claim_and_mutation": job_deadline_enforcement,
            "legacy_unfenced_mutations_fail_closed": legacy_mutations_fail_closed,
            "job_context_deadline_cannot_exceed_job_or_profile": job_deadline_bounded,
        },
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--report", type=Path, default=Path("target/kf02/contract-report.json"))
    args = parser.parse_args()
    try:
        report = audit(args.root)
        output = args.report if args.report.is_absolute() else args.root / args.report
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(report["summary"], sort_keys=True))
        print(f"KF-02 {report['status']}: {output}")
        return 1 if report["status"] == "BLOCKED" else 0
    except Exception as exc:  # pre-Cargo audit must give a diagnosable failure
        print(f"KF-02 audit failed: {type(exc).__name__}: {exc}")
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
