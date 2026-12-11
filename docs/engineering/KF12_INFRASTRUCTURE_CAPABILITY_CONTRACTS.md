# KF12 — Infrastructure Capability Contracts and Adapter Ecosystem

**Disposition:** `IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`  
**Updated:** 2026-11-23  
**Baseline:** `EGHIL-KF12-MANAGED-RUNTIME-SHUTDOWN-CANDIDATE.zip`  
**Evidence scope:** source inspection, Python regression tests, static source guards and JSON Schema validation only

## 1. Executive assessment

KF12 now has a materially stronger source candidate for infrastructure capability declarations and adapter semantics. Fifteen adapter manifests use schema version 2: fourteen external-provider declarations and one process-local memory-storage reference adapter. Their contracts define operation-specific consistency, ordering, durability, idempotency, cancellation, timeout, retry-safety and failure-mode behavior, with an explicit `default` operation contract. A strict Draft 2020-12 JSON Schema and Rust-side manifest validation reject incomplete or semantically inconsistent declarations.

The adapter kit adds typed operation semantics, bounded retry policy construction, a process-local sliding-window retry budget, a single-probe/epoch-fenced circuit breaker, fail-fast bulkhead permits, an explicit lifecycle controller with independent finite deadlines, and a credential-generation registry with readiness-before-swap, bounded overlap, use-time expiry/revocation and redacted diagnostic handles. The KF12 continuation adds `AdapterOperationRuntime`, a single managed execution boundary that derives these controls from the same validated manifest, verifies lifecycle readiness/deadline parity, enforces one end-to-end caller/operation deadline, combines bulkhead and breaker admission with operation-aware retry, and returns explicit reconciliation hand-offs for key-backed ambiguous effects.

The conformance model deliberately separates declaration from proof. The versioned matrix marks adapter capabilities as `declared_capabilities`, conformance cases as `NOT_RUN` or `UNSUPPORTED`, and Rust/provider/adversarial/shutdown qualifications as `NOT_RUN`. The fixture catalogue defines 23 provider-independent semantic fixtures; the derived failure-mode CSV contains 223 adapter-operation/failure rows. Neither artifact is presented as evidence of executed provider tests.

**KF12 remains not accepted.** The Rust source has not been compiled, the native test suite has not been run, no production provider conformance campaign has executed, and external provider factories are not yet wired through the shared host composition. One process-local memory-storage reference adapter is wired end-to-end and is explicitly declared volatile, not persistent. KF10 and KF11 remain `NOT_ACCEPTED` predecessor dependencies.

## 2. Implementation map

| Surface | Files / area | Candidate behavior |
|---|---|---|
| Typed operation contract | `platform/eghil-adapter-kit/src/contract.rs` | Typed consistency, ordering, durability, idempotency, cancellation, retry-safety and failure-mode enums; validates unsafe retry/idempotency combinations and operation timeout bounds |
| Manifest parsing | `platform/eghil-adapter-kit/src/manifest.rs` | Schema v2 with strict operation/default contracts, resilience, credential rotation and lifecycle deadlines; v1 parser path retained for compatibility |
| JSON Schema | `conformance/schemas/capability-manifest.v2.schema.json` | Draft 2020-12 strict schema; rejects unknown fields and invalid retry/credential/lifecycle combinations |
| Adapter declarations | `adapters/*/adapter.toml` | Fourteen external-provider declarations plus one process-local memory reference adapter; all use v2 manifests |
| Lifecycle | `platform/eghil-adapter-kit/src/lifecycle.rs` | Serialized construct/configure/start/readiness/health/drain/close state machine; per-stage timeout; failed/partial starts require drain before close; immutable deadline accessor for manifest/runtime parity |
| Managed runtime | `platform/eghil-adapter-kit/src/runtime.rs` | Shared `AdapterOperationRuntime` gates on readiness and composes operation semantics, caller/manifest deadline, bulkhead, breaker, retry budget, key requirements, ambiguity hand-off and redacted low-cardinality events |
| Host supervisor | `platform/eghil-adapter-kit/src/host.rs` | Registers unique long-lived runtimes, starts in registration order, rolls back partial startup in reverse order and performs reverse-order shutdown while continuing after per-adapter failures |
| Concrete reference adapter | `crates/adapters/src/storage/managed.rs`, `adapters/eghil-storage-memory/adapter.toml` | `ManagedInMemoryBlobStore` wires put/get/delete through one runtime and host supervisor; validates manifest key/object limits; explicitly volatile and single-instance scoped |
| Retry and resilience | `platform/eghil-adapter-kit/src/resilience.rs` | Operation-aware retry decisions; retry budget, breaker and bulkhead constructors read manifest values; one half-open probe; bounded fail-fast concurrency |
| Credential generations | `platform/eghil-adapter-kit/src/credentials.rs` | Monotonic generations, readiness validation before activation, bounded overlap, revocation/expiry checked at handle use, redacted `Debug` |
| Conformance model | `platform/eghil-adapter-kit/src/conformance.rs` | Versioned evidence generation; duplicate adapter IDs rejected; declarations are emitted as `NOT_RUN`, never promoted to passed tests |
| Machine-readable matrix | `conformance/evidence/adapters.json`, `conformance/kf12/adapter-capability-matrix.json` | Schema-v2 capability declarations, operation guarantees and explicit qualification status |
| Shared fixtures | `conformance/kf12/contract-fixtures.json` | Twenty-three provider-independent fixture definitions covering retry safety, budgets, breakers, bulkheads, lifecycle, credentials, redaction, ambiguity reconciliation, host startup rollback and reverse-order shutdown; all `NOT_RUN` |
| Failure-mode inventory | `conformance/kf12/failure-mode-matrix.csv` | 223 derived operation/failure-mode rows across fifteen manifests; every row remains `NOT_RUN` until adapter/provider execution evidence exists |
| Acceptance contract | `conformance/kf12/acceptance-contract.json`, `static-guard-report.json` | Machine-readable qualification gates and checked-in static guard output; source-only evidence and non-claims |
| Source guard | `scripts/kf12_adapter_contract_guard.py`, `scripts/tests/test_kf12_adapter_contract_guard.py` | Static contract assertions, matrix determinism, failure inventory and non-overclaim checks |

## 3. Contract invariants

### 3.1 Operation semantics are not interchangeable

Retry safety is declared per operation rather than inferred from adapter type. An operation with `unknown-outcome` cannot claim unconditional safe retry. `idempotent-only` requires a corresponding idempotency guarantee; `idempotency-key-required` requires key-backed semantics; and `reconcile-after-ambiguous` requires an unknown-outcome declaration plus a key-backed mechanism. Outbound sends and non-idempotent increments are conservatively not retried when their outcome is ambiguous.

The explicit `default` operation is a fallback, not a replacement for named operation contracts. Each named operation has a finite timeout and its own failure modes and semantic guarantees. Unsupported or weaker provider guarantees must not be silently upgraded by a common interface.

### 3.2 Retry, breaker and bulkhead boundaries

Retry construction is bounded by attempts, backoff, per-minute budget and total retry-time budget. Retry decisions incorporate the operation's safety declaration, caller key, ambiguous outcome, elapsed budget and attempt count. Ambiguity is evaluated before retryability, attempt ceilings and retry-budget exhaustion: reconciliation is a correctness hand-off, not another retry, so the final attempt must still hand off an indeterminate keyed write even when the provider error is classified non-retryable. A strict sliding-window budget is shared inside a process; it is not cluster-wide coordination. A deployment with several replicas can multiply effective retry capacity unless a shared budget or a measured policy accounts for the replicas.

The circuit breaker permits one half-open probe and fences stale completions using an epoch. The bulkhead uses a bounded semaphore and fail-fast acquisition rather than an unbounded waiter queue. `AdapterOperationRuntime` now provides a common composition point for those primitives. It is shared per configured adapter instance; clones share the retry budget, breaker and bulkhead. The runtime refuses operation calls before `Ready`, checks that its lifecycle controller uses the exact deadlines in the same manifest, and takes the minimum of the caller's absolute deadline and the manifest operation timeout. That deadline covers all attempts and backoff as one operation budget. Each attempt acquires a bounded bulkhead permit and breaker permit; RAII releases the bulkhead and treats a dropped in-flight execution as a breaker failure, including a half-open probe. A safe, retryable, non-ambiguous provider failure may be retried only when the process-local shared retry budget admits it. An ambiguous failure is refused or produces `ReconciliationRequired`; it is never blindly replayed.

The new `AdapterHostSupervisor` is the reusable host composition seam. It rejects duplicate adapter IDs, registers each long-lived runtime once, starts in registration order, rolls back the failing/previous adapters in reverse order, and continues shutdown after individual close failures. `ManagedInMemoryBlobStore` is the first concrete reference integration: it parses its dedicated volatile manifest, constructs one lifecycle/runtime pair, exposes a shared runtime handle for host registration, and routes put/get/delete through `AdapterOperationRuntime`. The adapter enforces the declared key/object limits and does not reuse the persistent local-storage manifest. This proves the local source composition pattern only. The other external-provider `adapters/*` directories remain manifest declarations; `crates/adapters/src/infra/*` remain simulated infrastructure adapters, not live cloud clients.

Runtime error surfaces are also constrained: `OperationFailure` and `AdapterExecutionError` use explicit redacted `Debug` implementations, while `Display` emits bounded categories/reasons rather than upstream diagnostic text. Invalid operation input is not echoed back to callers or logs. Provider diagnostics must use a separately reviewed redaction path; generic error formatting is not a diagnostic channel.

### 3.3 Lifecycle and shutdown

Constructors and static configuration must not hide network I/O. Start, readiness, health, drain and close have independent finite deadlines. If start was attempted, it may have partially allocated resources even when it fails or times out; successful drain is therefore required before close. A drain report is rejected when accepted in-flight work remains incomplete or reports timeout.

The generic lifecycle controller is reachable through the managed runtime. The runtime uses an atomic operation-admission gate: each accepted call holds an RAII lease, and drain/close close the same gate before waiting for all leases under one manifest deadline. Lifecycle transitions are serialized, direct close performs drain-before-close, and an interrupted `Draining` transition can resume through an idempotent provider drain. This closes the stale-`Ready` check race at the shared runtime boundary. `AdapterHostSupervisor` now supplies ordered startup, reverse-order rollback and reverse-order shutdown. The fixture catalogue includes two runtime shutdown-race cases and two host-supervision cases, all still `NOT_RUN`. A lifecycle controller cannot by itself guarantee that a provider accepted all durable messages or that an outbox/queue retains intent; concrete provider/host behavior must prove that.

### 3.4 Host supervision and concrete reference adapter

`AdapterHostSupervisor` owns the configured runtime list for one host process. Registration is allowed only before startup and rejects duplicate adapter IDs or runtimes that have already left `Constructed`. Startup runs configure/start in registration order. If configure or start fails, the host closes the failing instance and rolls back previous instances in reverse order; this includes draining an instance whose start may have partially allocated resources. Shutdown runs in reverse order, continues after individual failures and can be retried after a failed close.

`ManagedInMemoryBlobStore` is the first concrete adapter using this composition. It loads `adapters/eghil-storage-memory/adapter.toml`, constructs one long-lived `AdapterOperationRuntime`, exposes a clone of that runtime for host registration, and routes put/get/delete through the shared executor. The wrapper enforces declared `max_key_bytes` and `max_object_bytes`. Its manifest is intentionally `volatile`, `process_local` and `single-tenant-instance-only`; it is a reference/test adapter, not persistent local storage, shared multi-tenant storage or an S3 implementation. The remaining external provider directories do not yet have equivalent live factories.

### 3.5 Credential rotation and redaction

Credential generations are monotonic. A new candidate must pass a bounded readiness callback before activation. Existing leases are bounded by overlap and revoked/expired leases are checked again at use time, including leases issued before revocation. Diagnostic handles redact credential contents.

The generation registry is an in-memory handle/generation primitive. It does not fetch credentials from `SecretProvider`, establish a new database pool/client, atomically swap every adapter's live connections, revoke a remote provider credential or guarantee that all in-flight sessions have drained. Each concrete adapter must integrate retrieval, validate-new-connection, swap, overlap and cleanup.

## 4. Machine-readable evidence

| Artifact | Current content | Qualification meaning |
|---|---:|---|
| v2 adapter manifests | 15 (14 external-provider declarations + 1 memory reference adapter) | Source declarations only |
| Operation contracts | 58 entries (15 default + 43 named) | Contract claims, not provider proof |
| Failure-mode matrix | 223 rows | Every row `NOT_RUN` |
| Shared fixture catalogue | 23 fixtures | Authored, not executed |
| Capability evidence | Schema version 2 | `SOURCE_DECLARATION_ONLY`; provider/native/adversarial/shutdown `NOT_RUN` |
| Managed runtime/host/reference adapter tests | 20 Rust unit-test cases authored across `runtime.rs`, `host.rs` and `managed.rs` | Source is present; native execution is `NOT_RUN` because Cargo/rustc are unavailable |

The matrix uses `declared_capabilities` rather than `true_capabilities`. The latter would imply evidence that the current environment does not possess. A manifest declaration, even when schema-valid, is not a provider conformance result.

## 5. Verification evidence

| Check | Result | What it proves |
|---|---:|---|
| KF12 source guard | **42/42 passed** | Static assertions over manifests, contracts, managed runtime, host supervisor, reference storage wiring, resilience, credentials and evidence inventory |
| Python regression suite | **88/88 passed** | `scripts/tests` Python tests only; does not compile Rust or execute providers |
| JSON Schema | **15/15 passed** | All adapter TOML documents, parsed to JSON-compatible objects, satisfy Draft 2020-12 schema v2 |
| KF10 static guard | **80/80 passed** | Static tenant-source assertions only; does not accept KF10 |
| KF10.10 focused guard | **18/18 passed** | Static trusted-execution-ingress assertions only; does not accept KF10.10 |
| KF11 ingress guard | **26/26 passed** | Static HTTP/idempotency/CAS contract assertions only; does not accept KF11 |
| Python `compileall` | **PASS** | Python syntax only |
| Rust compile/tests/rustfmt/Clippy | **NOT RUN** | Rust toolchain is unavailable; workspace also references missing `crates/build` |
| Live provider contract suite | **NOT RUN** | No concrete provider conformance execution has been performed |
| Failure-mode/chaos suite | **NOT RUN** | Provider outage, throttling, partial response, timeout, TLS, expired credential and connection-reset cases remain unexecuted |
| Shutdown under load | **NOT RUN** | No live accepted-work drain or durable-intent preservation evidence |

The source guard, Python suite and JSON Schema checks do not establish Rust type correctness, provider compatibility or production resilience. Twenty Rust test cases are authored across the managed runtime, host supervisor and memory reference adapter, but were not compiled or executed; no native type/borrow checking or runtime lifecycle behavior is claimed.

## 6. Remaining acceptance blockers

1. Restore a buildable workspace by resolving the missing `crates/build` member/path dependency, then run pinned Rust formatting, metadata/check, tests, Clippy and doc tests.
2. Execute the shared contract fixtures against every supported adapter mode and attach immutable raw evidence, including provider-specific deviations and version/build identity.
3. Run the failure-mode matrix against live or hermetic provider fixtures for outage, throttling, partial response, timeout, TLS failure, expired credential and connection reset, including ambiguous outcome and delayed/duplicate effects.
4. Wire the remaining external provider factories and host-worker compositions into `AdapterHostSupervisor`; the memory reference adapter is the only concrete managed adapter today. Prove bounded startup/readiness/health and drain/close behavior under load without losing durable outbox/queue intent. The external adapter declaration directories still do not contain live provider implementations.
5. Attach production metrics/traces through `AdapterRuntimeObserver`, ensure one shared runtime per provider instance, propagate caller deadlines, and qualify whether retry budgets are shared across replicas or intentionally multiplied.
6. Integrate credential retrieval and generation rotation with each provider connection/pool refresh path; prove prepare-validate-swap, overlap, remote revocation and cleanup on live SecretProvider rotation events.
7. Close KF10 and KF11 predecessor acceptance gaps before relying on the adapter ecosystem for production tenant-isolated execution.

**Final disposition:** source implementation candidate; not production-qualified and not accepted.
