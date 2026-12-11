# KF-02 Implementation Report — Security Boundary Closure Update

**Phase:** KF-02 — Canonical Foundation, Kernel, Types and Error Contracts  
**Current state:** `BLOCKED` for acceptance  
**Implementation status:** source changes delivered; static regressions pass; Rust execution evidence unavailable

## Executive assessment

This update closes two source-level security bypasses identified during the initial KF-02 implementation:

1. The public raw `Engine::execute(Arc<ExecutionContext>, ...)` API is retained only for source compatibility and now unconditionally returns `DENIED`. It never calls the private execution pipeline.
2. `ExecutionBackend::run` now requires a non-cloneable, non-serializable `ExecutionPermit`. Only `eghil-engine` can construct the permit. PostgreSQL, MySQL and in-memory backends validate the permit against the immutable verified context and plan before acquiring a connection, beginning a transaction or constructing in-memory unit state.

The permit retains the exact immutable context allocation and is also checked against execution ID, principal ID, tenant ID, security plane, correlation ID, operation ID and execution profile. A copied context object with identical scalar values is not accepted as a substitute. `VerifiedExecutionContext` is additionally bound to the exact verifier instance pinned by the engine, preventing cross-engine handoff of a verified wrapper.

The command bus now supports one verification at ingress followed by multiple operations under the same bounded request through `verify_context`, `dispatch_verified` and `dispatch_handler_verified`. Legacy raw command dispatch methods are deprecated and fail closed. Agent and job adapters use the verified engine route. Job contexts explicitly carry the durable `execution_id`. The host signature additionally binds a versioned digest of the complete serialized `DurableJob` record; the adapter recomputes it before dispatch, so payload, schema version, attempt, queue, status, deadline, tenant, worker identity and claim timestamp cannot be substituted after signing.

This is not production certification. The missing `crates/build` package still blocks Cargo metadata, compilation and Rust tests. The production signer/replay bootstrap, key lifecycle, external authenticated ingress, signer isolation for job claims, error-boundary matrix and Rust target qualification remain incomplete. A dedicated monotonic durable-job claim generation and live-lease fencing have now been implemented in source and migrations, but require Rust/database integration qualification.

## Implemented foundation contracts

### Canonical identities and classifications

- Kernel owns the shared UUID identity wrappers and `OperationId`.
- `eghil-core` re-exports the canonical kernel definitions rather than maintaining parallel definitions for the shared types.
- Error classification types are owned by the kernel and re-exported through the foundation facade.
- The primitive authority registry records the intended canonical source and compatibility surfaces.

### Error contracts

- Kernel `AppError` serializes through `PublicError` only.
- The legacy foundation error is named `LegacyAppError` and its generic Serde projection emits only the approved public fields; internal diagnostics, metadata and correlation data are omitted from serialization and discarded during deserialization.
- HTTP uses the explicit public projection.
- The append-only error code registry reconciles to the kernel constants.
- Full worker, CLI, telemetry, SQL and WASM error mapping/canary coverage remains open.

### Time and primitive correctness

- Kernel monotonic deadlines have a checked timeout constructor which returns an error on overflow.
- The existing testkit deterministic clock implements the kernel clock contract with separate wall and monotonic domains.
- `RegionId::from_static` validates and constructs the supplied value instead of returning an empty identifier.
- Legacy wall-clock deadline semantics remain separate from kernel monotonic deadlines; no false alias is introduced.

## Host context trust boundary

### Active context and guest ABI

- Active `ExecutionContext` does not implement `Serialize` or `Deserialize`.
- Authority fields live in a private `Arc<ExecutionContextView>` and are exposed through immutable `Deref`; there is no `DerefMut` route and `Arc::get_mut` cannot mutate the authority view.
- `ContextBuilder` remains a structural, local construction API. `BuilderIssued` is not proof of authentication, membership, tenant access or scope.
- `ExecutionContextSnapshotV1` is a strict, data-only guest DTO. Its conversion creates `GuestSnapshot` and cannot promote itself to host authority.
- WASM host code serializes only the reduced guest snapshot. The SDK reconstructs a guest-origin context; the host engine and execution backends do not accept it.

### Signed host SnapshotV2

- `HostExecutionContextSnapshotV2` signs both the context payload and its exact `RuntimeSnapshot`, including generation and module pins.
- Ed25519 claims bind issuer, key ID, exact audience, issue/expiry times, random 128-bit nonce and SHA-256 digest of the complete host snapshot. An optional, 1 MiB-bounded application binding digest is also signed; ordinary request contexts omit it to preserve their V2 wire shape.
- `ContextVerifier` validates schema and nested unknown fields, structural bounds, key trust/revocation, issuer/audience, lifetime, clock skew, execution deadline, digest and signature before atomic nonce reservation.
- The verifier creates `VerifiedHost` contexts privately and the verification lease remains inside the immutable context, so clones cannot shed expiry.
- The async replay interface rejects process-local stores in production construction. A PostgreSQL adapter performs atomic insert-if-absent reservation with a primary key on `(issuer_id, nonce)`, forced RLS and a platform-only policy. `InMemoryContextReplayGuard` is test/development only.

### Engine and backend enforcement

- `Engine::with_context_verifier` pins the verifier at bootstrap.
- `Engine::verify_context` supports a single verifier admission for a bounded request; `execute_verified_context` checks that the wrapper belongs to that exact verifier and checks expiry at every operation.
- `Engine::execute_attested` remains the single-operation convenience route.
- Raw `Engine::execute` is deprecated and always denies; no raw context reaches `execute_inner`.
- The engine issues `ExecutionPermit` immediately before backend entry. Backends validate the exact context/plan binding before any I/O or state construction.
- The command bus, agent runtime and job runner expose/use verified adapters. A verified context can be reused for a bounded tool/command turn without replaying the same nonce for each internal operation. Jobs use a versioned binding over the complete serialized `DurableJob` and must match it before operation dispatch.

## Current audit evidence

| Evidence | Result | Qualification |
|---|---:|---|
| Combined Python regression suite | **58/58 PASS** | KF-00, KF-01 and KF-02 static source tests; includes fail-closed mutation contract checks |
| KF-02 contract audit | **38 PASS / 1 BLOCKER / 6 WARNINGS** | 45 checks; blocker is inherited missing build crate |
| KF-00 repository audit | BLOCKED | Missing `crates/build` and three dependent source/lock references |
| KF-01 architecture guard | BLOCKED | Same missing package plus human ownership/ratification decisions remain pending |
| Cargo TOML syntax parse | **99 parsed / 2 known template placeholders excluded** | Syntax validation only; does not resolve workspace dependencies or replace `cargo metadata` |
| CI YAML syntax parse | **2/2 PASS** | YAML syntax only; not a GitHub Actions execution result |
| Shell syntax | **`bash -n scripts/kf02-verify.sh` PASS** | Syntax only; not a full verification runner execution |
| Rust format/build/unit/integration/Clippy | **NOT RUN** | `cargo`, `rustc` and `rustfmt` are unavailable |
| PowerShell runner | **NOT RUN** | PowerShell is unavailable |

The static dependency graph is a source-level scan. It is not Cargo's resolved feature-aware graph. No claim of Rust compilation, Wasmtime runtime qualification, database integration tests or CI-host execution is made.

## Current findings

### Blocking

**KF00-BUILD-001 — missing `crates/build` source.** The workspace still declares this package, the root workspace dependency and the multi-tenant example point to it, `xtask` imports its semantic change classifier and trace APIs, and `Cargo.lock` has a local `build@0.1.0` package record. The exact source package must be restored from a matching revision or removed through a separately reviewed migration of every consumer and acceptance contract. No stub was introduced.

### Warnings — production integration and qualification

**KF02-SEC-002 — signer and replay deployment.** The PostgreSQL cluster-wide adapter and migration exist, but production bootstrap has not demonstrated that every verifier replica uses the primary database through the dedicated `eghil_platform` pool. External ingress still needs authentication, membership and scope resolution before signer access. Key storage, rotation, revocation propagation and MySQL shared replay remain open.

**KF02-SEC-004 — durable job claim provenance and fencing.** The signed host envelope binds the complete versioned `DurableJob` serialization, including payload, schema version, attempt, max attempts, queue, status, deadline, tenant, worker identity, claim timestamp, execution ID and `claim_generation`. PostgreSQL, MySQL and in-memory claim/reclaim paths advance the independent generation. Fenced terminal mutations compare generation, worker identity, live lease and hard deadline. Deadline sweeps now terminalize expired pending/running jobs and reclaim expired leases only before the hard deadline; tenant sweeps remain scoped. The remaining production issue is `JobEngineRunner`'s convenience signer path: it can still sign a caller-supplied `DurableJob` rather than an authoritative live claim obtained through an authenticated broker. The worker's direct-handler environment bypass has been removed, so without trusted issuer/broker configuration its engine path fails closed. Database and Rust qualification remain outstanding.

**KF02-SEC-005 — legacy unfenced job mutations.** Resolved at source level. ID-only `complete`, `fail`, tenant `complete_for`/`fail_for`, and `defer` compatibility methods fail closed. Tenant-scoped helper methods accept a claimed job record and delegate to fenced APIs. Unfenced administrative `kill` is restricted to unclaimed pending/failed work; running jobs require `kill_claim`.

**KF02-ERR-002 / KF02-ERR-003 — public error boundary.** Worker, CLI, telemetry, SQL and WASM mapping/canary coverage remains incomplete. HTTP custom metadata/renderers need an explicit public-data allowlist.

**KF02-CLK-001 — legacy wall-clock API.** Compatibility semantics remain distinct from monotonic kernel deadlines and need a migration plan.

**KF02-TEST-001 — Rust validation.** Format, compile, tests, feature-matrix, Clippy, compile-fail and supported OS/target execution remain outstanding.

## Acceptance state

| Gate | State | Why |
|---|---|---|
| G01 — canonical type graph | PARTIAL | Shared identity/classification ownership is unified; legacy error bridge remains |
| G02 — stable error contract | PARTIAL | Kernel and HTTP projections exist; exhaustive transport metadata policy/matrix is incomplete |
| G03 — trusted execution context | BLOCKED | Raw engine/backend bypasses are closed, but external authenticated ingress, job claim-broker signer isolation, production replay wiring and store-issued lease-fencing qualification are not complete |
| G04 — secret redaction | PARTIAL | Kernel and generic legacy serializer are redacted; full boundary canary sweep is incomplete |
| G05 — deterministic primitive conformance | PARTIAL | Core primitives are changed; Rust/property/cross-platform/cancellation evidence is unavailable |

## Exit criteria

1. Recover the exact `crates/build` package or approve and implement a complete source/consumer migration.
2. Run `cargo fmt --all -- --check`, `cargo metadata --locked`, full workspace tests, feature/target matrix, compile-fail checks and Clippy on supported OS images.
3. Wire authenticated HTTP/CLI/worker ingress to identity, membership, tenant and scope resolution before any signing capability is available.
4. Wire every production verifier instance to the primary PostgreSQL replay store via the dedicated platform role; qualify cross-replica replay races, expiry, cleanup and database-failure behavior. Add equivalent support if MySQL is a supported production topology.
5. Keep legacy unfenced mutation APIs fail-closed; remove `JobEngineRunner`'s caller-snapshot signing path and wire a claim broker that reloads the current claim from the store only after authenticated worker/tenant/scope resolution; qualify monotonic generation, hard deadline and 900-second lease checks against PostgreSQL/MySQL; test crash, defer, same-worker ABA and cross-replica reclaim scenarios.
6. Provision signing keys through an operator-controlled secret manager/HSM/KMS path and test rotation, overlap, revocation and propagation.
7. Add real transport body-size caps before deserialization and host integration tests for audience/key mismatch, expiry, replay, runtime generation tamper, cross-tenant substitution, direct backend calls and cancellation.
8. Complete secret canary and mapping tests for HTTP, jobs, CLI, telemetry, SQL and WASM error surfaces.

**Verdict:** the raw engine/backend execution bypasses and ID-only job mutation bypasses are closed in source. Durable hard-deadline and reclaim parity has been added, and the worker's environment bypass is removed. KF-02 remains blocked by the inherited missing package, an unimplemented production claim broker/signer bootstrap, and unexecuted Rust/database qualification. Do not treat KF-03 dependencies as satisfied yet.
