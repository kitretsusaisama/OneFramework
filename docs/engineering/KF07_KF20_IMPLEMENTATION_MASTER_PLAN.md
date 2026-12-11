# EGHIL KF07–KF20 Implementation Master Plan

**Source baseline:** `eghil-platform-kf06-closure-audit-2026-11-22.zip`  
**Audit date:** 2026-11-22  
**Status:** `IN_PROGRESS — NOT RELEASE-QUALIFIED`  
**Scope:** KF07 through KF20, following the phase map supplied with the implementation request.

> This plan is source-led. A crate, module, SQL migration, test function, static guard, or architecture document is not proof that a phase works in production. No KF may be marked complete until its native build, integration, security, resilience, performance, and operational acceptance evidence is present.

## 1. Executive disposition

The archive contains a substantial Rust workspace and concrete source for all fourteen named capability areas. The correct engineering conclusion is not that the phases are complete: the baseline has hard repository and qualification blockers that prevent trustworthy native execution.

### Current global blockers

1. **Workspace integrity:** `Cargo.toml` names `crates/build` as a workspace member and local dependency, but that directory is absent. `Cargo.lock` contains an orphaned local package named `build`. `examples/multi-tenant-saas` also references the missing package. The exact source revision must be restored, or a reviewed retirement/migration ADR must remove every consumer and regenerate the lockfile using Cargo. A placeholder crate is prohibited because it would conceal a missing architectural capability.
2. **Native toolchain unavailable in this execution environment:** the repository pins Rust `1.92.0`; `cargo`, `rustc`, and `rustfmt` are unavailable here. The Rust changes made in this increment have therefore **not** been compiled, formatted by rustfmt, or executed.
3. **Live infrastructure unavailable:** PostgreSQL, MySQL, Redis, and message-broker qualification could not be run. In particular, no claim about database isolation, migration safety, cross-process idempotency, or queue behavior can be made from the Python guard suite.
4. **KF06 remains blocked:** the source's own closure auditor reports `NOT_ACCEPTED_BLOCKED`. The PostgreSQL and MySQL recovery commit stores are missing; required supervised workflow loops are not composed into the host; cross-adapter fixtures and CONT-06 qualification remain open.
5. **No Git metadata:** the uploaded ZIP has no `.git` directory. Its exact commit ancestry and a repository-native diff cannot be established from this artifact.

### What was actually changed in this increment

- **KF14 local sandbox:** idempotency cache identity is now scoped by `(tenant_id, tool_name, tool_version, key)`, same-key concurrent calls are serialized within one process, and cached replay results carry the current invocation ID. Regression tests were added for cross-tenant isolation, concurrent same-key execution, and replay correlation identity.
- **KF20 SLO reporting:** missing metrics now evaluate to `SloStatus::NoData` rather than `Met`; a `eghil_slo_data_available` Prometheus gauge distinguishes missing telemetry from a non-breached objective. A regression test was added.
- **Repository-level Python guard suite:** `python3 -m pytest -q scripts/tests` passed **101/101**. This validates only that Python script/test suite. It is not evidence that any Rust crate compiles or that any database/runtime path works.

These changes are narrow source hardening, not completion of KF14 or KF20.

## 2. Complete phase map

| Phase | Required engineering scope | Principal source areas found | Current evidence disposition |
|---|---|---|---|
| KF07 | Durable mutations, transaction semantics, idempotency | `platform/eghil-transaction`, `platform/eghil-command`, `platform/eghil-engine`, `crates/adapters/src/database/{postgres,mysql}` | Source exists; current engine idempotency check/store boundary is not atomic with mutation. Native and live DB proof absent. |
| KF08 | Persistence, PostgreSQL/MySQL dialects, migrations, query engine and ORM | `crates/adapters/src/database`, `database/migrations*`, `platform/eghil-query`, `platform/eghil-entities` | Large implementation exists; real dual-database migration, query-plan, rollback and concurrency qualification absent. |
| KF09 | Identity, authentication, sessions, authorization and delegated authority | `platform/eghil-identity`, `eghil-sessions`, `eghil-tokens`, `eghil-policies`, `eghil-scopes`, `eghil-elevation`, `crates/platform-services/src/{identity,authorization}` | Source exists; adversarial auth/session/token/delegation and revocation qualification absent. |
| KF10 | Tenant authority, isolation and tenant lifecycle | `platform/eghil-tenancy`, `eghil-ownership`, `eghil-context`, `crates/platform-services/src/tenancy`, database RLS migrations | Source exists; PostgreSQL non-owner RLS and MySQL principal/schema isolation proof absent. |
| KF11 | HTTP ingress, API resources, validation, middleware and presentation | `platform/eghil-http`, `eghil-views`, `eghil-validation`, route/resource modules | Source candidate now includes bounded ingress/versioning, validation budgets, aggregate multipart limits, transaction-bound PostgreSQL/MySQL idempotency receipts, fenced failure cleanup, revision ETags and an appointment route wired to model-store CAS, plus OpenAPI/CORS contracts. Replay-before-binding for missing resources, complete mutation/DTO audits, native Rust, live DB/proxy and fuzz qualification remain open; `NOT_ACCEPTED`. |
| KF12 | Infrastructure capability contracts and adapter ecosystem | `platform/eghil-adapter-kit`, `eghil-contracts`, `crates/adapters`, `eghil-configuration` | v2 manifests, typed operation semantics, managed runtime, atomic admission/drain, host supervisor and one volatile memory-storage reference adapter are wired; external provider factories/native/provider/shutdown qualification remains NOT_RUN. Runtime policy review corrected the ordering so ambiguous outcomes always produce reconciliation/refusal independent of retry ceiling; the final-attempt ambiguous-reconciliation regression is authored but not executed; the fixture catalogue now contains 21 NOT_RUN cases, including two shutdown-race cases; the runtime closes admission atomically and waits for accepted-operation leases before provider drain/close. |
| KF13 | Durable events, outbox/inbox, jobs, schedulers, workflows and sagas | `platform/eghil-events`, `eghil-jobs`, `eghil-scheduler`, `crates/platform-services/src/{events,workflows}`, messaging adapters | Source exists; KF06 host composition, durable recovery, timer/signal and cross-DB race blockers remain. |
| KF14 | AI agents, tool governance, retrieval and model execution | `platform/eghil-agents`, `eghil-tools`, `eghil-client`, `eghil-mcp`, platform-services AI/retrieval | Local tenant/tool-scoped single-flight hardening added; durable idempotency, policy enforcement and hostile-tool qualification remain. |
| KF15 | Release trust, signing, provenance, SBOM and installer safety | `crates/release`, `platform/eghil-integrity`, `platform/eghil-deployment`, `install`, `trust` | Source exists; trusted release pipeline, key lifecycle, clean-machine installation and rollback proof absent. |
| KF16 | Control plane, fleet governance and infrastructure orchestration | `crates/control`, `platform/eghil-runtime-control` | Substantial source and test files exist; multi-node reconciliation, fencing, disaster recovery and rollout proof absent. |
| KF17 | Immutable runtime generations, no-rebuild evolution and cutover | `crates/runtime`, `platform/eghil-runtime-data-plane`, `platform/eghil-lifecycle`, missing build-plane package | Runtime source exists; missing `crates/build` blocks trustworthy build-plane/no-rebuild claims. |
| KF18 | WASM extension ecosystem, Component Model, ABI and SDK | `platform/eghil-wasm`, `platform/eghil-contract`, `platform/eghil-sdk`, WIT definitions | Source/fixtures exist; target builds, ABI compatibility and hostile-guest sandbox tests absent. |
| KF19 | Enterprise data platform, lineage, governed retrieval, CDC and deletion | `platform/eghil-entities`, `eghil-search`, `eghil-export`, compliance/knowledge services | Major governance state is process-local `Arc<RwLock<HashMap<...>>>`; durable lineage/deletion and end-to-end CDC proof absent. |
| KF20 | Observability, performance, capacity and cost governance | `platform/eghil-telemetry`, `eghil-tracing`, `eghil-metrics`, `eghil-logging`, `eghil-buffer`, `eghil-pipeline`, metering services | Missing-data SLO defect corrected in source; full instrumentation, alerting, SLO validation and capacity/cost evidence absent. |

## 3. Non-negotiable engineering constitution

Every KF implementation must preserve these invariants. A local phase cannot weaken a system-level invariant to meet its own milestone.

### 3.1 Authority and identity

- Every request, command, job, event, timer, workflow, tool invocation and administrative operation carries an authenticated principal and explicit platform/tenant scope.
- Tenant identity is derived from authenticated authority, not trusted from an arbitrary request body, header, queue payload or tool argument.
- Platform/global scope is represented explicitly. Do not use nullable tenant identifiers as a cross-database scope discriminator where primary-key nullability or unique-index semantics differ.
- Delegation is explicit, purpose-bound, time-bounded, revocable, audience-limited and auditable. A delegated token never silently becomes the delegator's unrestricted authority.
- Resource-level ownership/fencing must be checked at the resource mutation boundary; an instance-local sequence is not a substitute for a resource-scoped fence.

### 3.2 Durable mutation and idempotency

- Idempotency identity includes tenant/platform scope, operation identity, contract/schema version and caller key. The payload has a canonical, versioned cryptographic digest; never use `DefaultHasher` as a persisted cross-version digest contract.
- Reservation, business mutation, version/delta, audit record, outbox intent and terminal idempotency receipt are committed atomically where they share a database.
- A unique key or row lock is the concurrency authority. A read-before-write check is not sufficient.
- Same key + same canonical request returns the same committed outcome; same key + different request conflicts. Lost acknowledgements must be reconcilable without repeating an external side effect.
- External provider calls use durable intent and provider idempotency. After an ambiguous timeout, persist `Indeterminate` and reconcile; never blind-retry a possibly accepted non-idempotent call.
- Every retry has bounded attempts, jittered backoff, deadline budget, poison handling and a recorded terminal state.

### 3.3 Storage and tenant isolation

- PostgreSQL and MySQL must implement the same semantic contract even where SQL mechanisms differ.
- Every tenant-owned PK/FK/query/unique key includes the appropriate scope. Query builders must not silently drop scope predicates.
- PostgreSQL RLS must be tested as a non-owner/non-superuser role with `FORCE ROW LEVEL SECURITY` where appropriate; tests using an owner connection are not acceptable isolation proof.
- MySQL isolation needs an explicit real-principal/schema strategy. Application-only tenant filters are not an adequate substitute for defense in depth.
- Migrations must support clean install, upgrade from supported versions, failure rollback, rerun/idempotence where specified, and backup/restore compatibility.
- Transaction lock order is documented and consistent. Deadlocks are observable and retried only for known-safe transactional failures.

### 3.4 Events, jobs and workflows

- Domain mutation and outbox intent are committed in one database transaction; publish is at-least-once, with consumer inbox/deduplication and idempotent effects.
- Durable jobs have stable IDs, scoped uniqueness, DB-clock leases, exact owner/token/generation checks, heartbeats, bounded claims and reclaim rules.
- Workflow definitions/versions are immutable and pinned to execution. Every step has stable identity and durable intent/outcome/checkpoint.
- Saga compensation is itself a durable forward action in reverse dependency order. Uncertainty remains explicit; compensation does not claim success without proof.
- Timers, deadlines, approvals, signals, event waits and recovery actions are DB-clock based and race-safe.
- Recovery execution has its own claim/fence; it must not replace the canonical KF05 resource fence for a shared resource.

### 3.5 Security, privacy and supply chain

- Default deny; least privilege; no implicit capability escalation; no trust in unsigned metadata.
- Secrets are never logged, placed in metric labels, emitted in error bodies or persisted in plaintext where a secret store/envelope is required.
- Tool/model/agent execution has policy evaluation, sandbox/resource bounds, output validation, tenant-safe caches and audit receipts.
- Release artifacts are reproducible or explainably attested, signed, provenance-bound and verified before installation or activation.
- SBOM, dependency/license policy, vulnerability disposition, signing-key rotation, revocation and rollback are release gates.
- Deletion workflows must prove propagation to every registered sink, replica, export, cache and derived index, subject to legal hold and retention rules.

## 4. Dependency order and execution strategy

The phase numbers are a roadmap, not permission to ignore prerequisite closure. The recommended implementation order is:

1. **KF00/KF06 unblock:** repair source-of-truth workspace integrity; qualify existing KF06 persistence/host/recovery before depending on durable workflow semantics.
2. **KF07:** make mutation and idempotency semantics correct at the transaction boundary.
3. **KF08:** qualify and complete the shared persistence layer on both PostgreSQL and MySQL.
4. **KF09 and KF12 in parallel:** complete the identity/authority baseline and formalize adapter capability contracts.
5. **KF10:** bind all storage and execution paths to tenant authority and isolation.
6. **KF11:** expose only authenticated, validated, scope-bound application behavior through HTTP/API presentation.
7. **KF13:** complete events/jobs/scheduler/workflows using KF06 and KF07/08 durable primitives.
8. **KF14:** use the authenticated authority, durable event/job contracts, and adapter boundaries for governed model/tool execution.
9. **KF15:** establish release provenance and installation trust before fleet rollout and extension distribution.
10. **KF16:** build fleet/control-plane reconciliation with authenticated control authority and signed release inputs.
11. **KF17:** complete immutable runtime generations and cutover only after the missing build plane is restored/retired through an approved decision.
12. **KF18:** expose WASM extension capability only after release trust, tenant authority and runtime-generation contracts are qualified.
13. **KF19:** build durable lineage/CDC/deletion over the storage and event foundations.
14. **KF20:** instrument from the start; make final SLO, capacity, performance and cost acceptance after real workloads exist.

Observability (KF20) is not deferred until the end: each phase emits its own low-cardinality metrics, traces, structured logs and audit events. KF15 provenance and key management also start before any production deployment, not at the last phase gate.

## 5. Detailed phase implementation and exit criteria

Each phase below defines implementation work, negative tests and its release gate. “Existing” means source was found in this archive; it is not a completion claim.

### KF07 — Durable mutations, transaction semantics and idempotency

**Objective:** one logical command has one durable outcome, even under concurrency, retries, process crashes and lost acknowledgements.

**Work packages**

- KF07.01 — Map all mutation entry points: command engine, repositories, transaction runner, event/outbox, audit and version/delta writes. Classify each effect as DB-only, provider-side-effect, or mixed.
- KF07.02 — Define canonical request identity: normalized serialization rules, digest algorithm/version, tenant/platform scope kind and key, operation name/version, schema version and idempotency key constraints.
- KF07.03 — Replace engine-level check-then-store with a transaction-bound idempotency port. A port method must own reserve/execute/complete or accept a transaction capability that proves all writes share the same transaction.
- KF07.04 — Implement equivalent PostgreSQL and MySQL algorithms using unique constraints/row locking and explicit conflict handling. Inspect rows affected and distinguish replay, conflict, in-progress and indeterminate states.
- KF07.05 — Make business mutation, expected-version check, audit append, outbox intent and terminal receipt atomic. Add explicit transaction-scoped APIs; prevent nested independent connections from escaping the unit of work.
- KF07.06 — Add crash recovery for a reserved operation whose caller disappeared, including lease/owner expiry and reconciliation. A non-idempotent provider effect that may have happened stays indeterminate until the provider confirms its state.
- KF07.07 — Define retry classification for serialization failure, deadlock, lock timeout, connection loss before commit, connection loss after uncertain commit, and permanent constraint violations.

**Required adversarial tests**

- 100+ parallel requests with same key and same payload across multiple processes: exactly one mutation and one durable result.
- Same key with different payload/operation/version/tenant: deterministic conflict and no cross-scope result leak.
- Kill process before commit, after commit and before response; restart and retry each case.
- Drop client acknowledgement after database commit; prove retry returns original outcome.
- PostgreSQL serialization failures/deadlocks and MySQL deadlocks/lock timeouts: only safe transactions retry.
- Outbox/audit failure must roll back the business mutation; publisher failure after commit must not lose event intent.

**Exit criteria**

- One common adapter conformance suite passes against live PostgreSQL and MySQL.
- Every mutation route is proven to participate in the correct transaction boundary.
- No `DefaultHasher` or read-before-write-only idempotency remains in a persisted path.
- Query plans and lock behavior reviewed; unique constraints are the correctness authority.
- Crash/lost-ack tests demonstrate exactly-once logical effect (not exactly-once message delivery).

### KF08 — Persistence, SQL dialects, migrations, query engine and ORM

**Objective:** same domain semantics across supported database engines, with predictable schema evolution and safe query construction.

**Work packages**

- KF08.01 — Inventory every query and migration; tag dialect-specific behavior and all tenant-owned tables.
- KF08.02 — Centralize dialect capabilities: placeholder syntax, returning/output behavior, upsert, JSON, arrays, locking, pagination, generated IDs, transaction isolation, DDL transactionality and index semantics.
- KF08.03 — Define schema migration ledger with immutable migration identity, checksum, dependency ordering, lock/lease, applied-by/version metadata and failure state.
- KF08.04 — Implement migration planning, preflight, backup/restore requirements, online expand/contract changes and deterministic rollback strategy. Do not promise down-migrations for irreversible data transformations; document forward repair instead.
- KF08.05 — Harden query AST/compiler: parameter-only values, identifier allowlists, explicit tenant scope, stable ordering, limit ceilings and safe empty-list semantics.
- KF08.06 — ORM identity map/change tracking must be transaction-scoped; lazy loading must not cause hidden N+1 queries or bypass scope; bulk operations must preserve hooks/audit rules or explicitly opt out.
- KF08.07 — Add pool lifecycle, connection validation, statement/transaction timeout, cancellation behavior, prepared statement policy and leak detection.

**Required adversarial tests**

- Fresh install, each supported upgrade path, failed migration rollback/recovery, reapply behavior and restore from backup for PostgreSQL and MySQL.
- Run tests as restricted production-like database principals, not only migration owner.
- Query-injection corpus, identifier injection, Unicode/collation edge cases, null semantics, large `IN` lists and hostile pagination values.
- Concurrent migration attempt, connection loss, pool saturation, deadlock and replica lag.
- ORM stale identity, dirty writes, optimistic concurrency conflict, transaction rollback and tenant boundary tests.

**Exit criteria**

- Dialect conformance matrix passes for all supported features; unsupported semantics fail explicitly.
- All migrations are checksummed and produce the expected schema on both engines.
- `EXPLAIN`/query-plan baselines exist for critical paths and high-volume indexes.
- ORM/query tests prove tenant predicates cannot be omitted through public APIs.
- Backup/restore and migration rollback/forward-repair procedures are rehearsed.

### KF09 — Identity, authentication, sessions, authorization and delegated authority

**Objective:** every action is attributable to an authenticated principal with narrowly scoped, revocable authority.

**Work packages**

- KF09.01 — Define canonical principal, subject, service identity, credential, session, device and authentication assurance models.
- KF09.02 — Complete credential lifecycle: password policy/hash upgrade, MFA/passkeys where supported, recovery, lockout, rate limits and credential revocation.
- KF09.03 — Harden token issuance/verification: issuer, audience, expiry, not-before, key ID, algorithm allowlist, rotation, revocation and replay controls.
- KF09.04 — Sessions: opaque high-entropy session IDs, server-side revocation, rotation on privilege change, secure cookie contract, idle/absolute expiry and CSRF protection where cookie-authenticated.
- KF09.05 — Centralize authorization decisions with resource/action/context; make default deny and deny-on-policy-error explicit.
- KF09.06 — Delegation: purpose, audience, scope, max depth, expiry, revocation, proof of delegator authority and explicit “act-as” audit fields.
- KF09.07 — Break-glass/elevation: just-in-time, reason-bound, approval-bound, time-limited, revocable and separately alerted.

**Required adversarial tests**

- Token algorithm confusion, key rollover, unknown `kid`, stale issuer/audience, clock skew and revoked token/session.
- Session fixation, CSRF, stolen refresh token reuse, concurrent refresh race and logout propagation.
- Privilege escalation through role changes, nested groups, delegated scopes, service accounts and tenant switching.
- Policy service timeout/invalid policy must deny high-risk operations; no stale cache may extend revoked authority beyond the declared bound.
- Brute-force, credential stuffing and recovery abuse rate tests.

**Exit criteria**

- Threat model and permission matrix approved; every endpoint/job/tool maps to an authorization action.
- Auth/session tests pass against the real persistence and cache layers.
- Revocation, key rotation and delegated authority behavior verified across multiple service instances.
- Audit log can identify actor, effective subject, delegation chain, policy version and decision reason without leaking credentials.

### KF10 — Tenant authority, isolation and lifecycle

**Objective:** tenant separation is an enforceable property of identity, storage, execution, cache, queues and operations.

**Work packages**

- KF10.01 — Define platform, tenant, branch/project and resource scope hierarchy with explicit authority transition rules.
- KF10.02 — Make tenant context immutable after authentication and pass it explicitly through ports; prohibit ambient/global tenant mutation.
- KF10.03 — Add tenant scope to primary/foreign/unique keys, cache keys, idempotency identities, event/job envelopes, object storage paths, search indexes and audit references.
- KF10.04 — PostgreSQL: set scope transaction-locally, FORCE RLS where needed, no `BYPASSRLS`, restricted app roles, owner isolation and tests under non-owner roles.
- KF10.05 — MySQL: implement and document an actual principal/schema isolation and connection lifecycle strategy; session variables alone are not treated as a security boundary.
- KF10.06 — Tenant lifecycle: provision, activate, suspend, quarantine, export, migrate, delete and restore with state-machine guards and auditable operations.
- KF10.07 — Cross-tenant support operations require approved, purpose-limited, time-bounded delegation and per-resource authorization.

**Required adversarial tests**

- Swap tenant ID in headers/body/queue messages; attempt cache-key collision and direct repository access.
- Pool connection reuse after tenant context; cancellation/rollback and session reset prove no context bleed.
- PostgreSQL owner vs non-owner behavior; RLS policy bypass attempts; direct SQL query attempts.
- MySQL application role, read replica, background worker and admin path tested separately.
- Tenant suspension/deletion racing with requests, jobs, workflows, exports and provider callbacks.

**Exit criteria**

- Threat matrix passes for HTTP, DB, cache, queue, search, object storage, model/tool and control-plane surfaces.
- Every tenant-owned resource has a documented isolation strategy and negative test.
- Tenant lifecycle operations are resumable/idempotent and produce verifiable audit evidence.

### KF11 — HTTP ingress, API resources, validation, middleware and presentation

**Objective:** ingress is bounded, authenticated, correctly ordered, versioned and unable to bypass domain policy.

**Work packages**

- KF11.01 — Define API version/deprecation policy, error envelope, correlation/trace propagation and request/response schema compatibility.
- KF11.02 — Enforce body/header/query/path limits before expensive parsing; reject ambiguous content types, malformed encodings and duplicate security-sensitive headers.
- KF11.03 — Middleware order: request ID/trace, network/trusted-proxy boundary, size/rate limits, authentication, tenant context, authorization, validation, handler, response audit.
- KF11.04 — Request validation uses compiled schemas and bounded recursion/collection sizes; no raw untrusted value becomes SQL identifier, template expression or filesystem path.
- KF11.05 — Resource presenters use explicit response DTOs; prohibit accidental serialization of internal fields, secrets or unbounded object graphs.
- KF11.06 — Add idempotency keys, ETags/If-Match, pagination cursors and request deadlines to mutation/read APIs where contract requires them.
- KF11.07 — Generate and diff OpenAPI/schema outputs; compatibility checks gate releases.

**Required adversarial tests**

- Fuzz parsers, validators, path normalization, content type, multipart and serialization.
- Authentication/authorization order tests: unauthenticated or unauthorized input must not trigger validation side channels or handler effects.
- Oversized/deep JSON, decompression bombs, slow clients, duplicate headers and proxy spoofing.
- API version compatibility, malformed cursor, stale ETag and retry with idempotency after lost response.

**Exit criteria**

- Public routes have explicit auth/scope/validation/resource contracts.
- OpenAPI contract tests and fuzz campaigns pass within defined resource budgets.
- No internal entity/model is serialized directly to public output without a reviewed DTO.
- End-to-end tests exercise a real host against real persistence.

### KF12 — Infrastructure capability contracts and adapter ecosystem

**Objective:** infrastructure capabilities are explicit contracts, not accidental dependencies on one vendor SDK.

**Work packages**

- KF12.01 — Define capability interfaces for database, cache, blob/object storage, queue, pub/sub, secrets, mail, clock, telemetry and provider execution.
- KF12.02 — Each adapter declares capabilities, limits, consistency, ordering, durability, idempotency, timeout, cancellation and failure semantics.
- KF12.03 — Standardize adapter lifecycle: construct, validate/configure, start, readiness, health, drain, close; avoid network work hidden in constructors. A shared `AdapterOperationRuntime` now gates calls through an atomic admission lease, validates lifecycle deadline parity, and drains accepted operations before provider shutdown. `AdapterHostSupervisor` owns registration/start/rollback/reverse shutdown, and `ManagedInMemoryBlobStore` is the first concrete reference adapter; other provider adapters still need long-lived runtime wiring.
- KF12.04 — Contract fixtures test semantics independent of provider; provider-specific tests prove deviations.
- KF12.05 — Add retries/circuit breakers/bulkheads only where operation semantics permit; expose retry budgets and prevent retry multiplication across layers. The shared executor composes these controls against one absolute caller/operation deadline; retry budgets remain process-local and per-provider production metrics/distributed quota qualification are open.
- KF12.06 — Add credential rotation, connection refresh, adapter version compatibility and secret redaction.

**Required adversarial tests**

- Adapter contract corpus runs against each supported implementation.
- Provider outage, throttling, partial response, timeout, TLS failure, expired credential and connection reset.
- Idempotency/ordering/consistency under duplicate and delayed delivery.
- Shutdown under load drains bounded work and closes resources without dropping durable intents.

**Exit criteria**

- Capability matrix is machine-readable and versioned.
- Every production adapter passes the shared contract suite plus provider-specific tests.
- Unsupported guarantees are surfaced at configuration/compile time rather than silently degraded.

### KF13 — Durable events, outbox/inbox, jobs, schedulers, workflows and sagas

**Objective:** asynchronous execution survives crash, duplication, reordering, lease expiry and external uncertainty.

**Current source checkpoint — 2026-11-24:** the source archive now includes a dedicated local job-intent outbox handoff (`eghil.jobs.enqueue`) with exact-topic, token-fenced PostgreSQL/MySQL claims; generic broker claims exclude that local topic; a stable job UUID and read-back reconciliation handle uncertain enqueue outcomes; and the host exposes `jobs.intent_publisher` plus a supervised local handoff loop. This is an at-least-once bridge between two stores, not a cross-store atomic transaction. The scheduler remains in-memory and directly enqueues into `JobStore`; no durable schedule occurrence/outbox transaction is implemented. The KF06 `WorkflowRecoveryOperationCommitStore` port still has no PostgreSQL/MySQL implementation in this opened source archive. See `docs/engineering/KF13_CONTINUATION_01_LOCAL_JOB_OUTBOX_HANDOFF.md` and `docs/engineering/KF13_SCOPE_RECONCILIATION.md`. KF13 remains `IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`.

**Work packages**

- KF13.01 — Close KF06 before building further workflows on it: missing `WorkflowRecoveryOperationCommitStore` for PostgreSQL/MySQL, host loops, timer/deadline/approval/event-signal/recovery/compensation services and cross-adapter race tests.
- KF13.02 — Transactional outbox with monotonically ordered per-aggregate/event sequence and bounded leasing; durable inbox dedupe by consumer + message identity.
- KF13.03 — Job state machine with DB-clock claim, owner/token/generation, heartbeat, cancellation, attempts, backoff, deadline and poison/dead-letter handling.
- KF13.04 — Scheduler with durable schedule definition/version, occurrence uniqueness, misfire policy, DST/clock handling and leader/fencing semantics.
- KF13.05 — Workflow version pinning, stable step IDs, execution/checkpoint snapshots and state transition guards.
- KF13.06 — Saga compensation ledger, reverse dependency order, independent retry budget and indeterminate external-effect handling.
- KF13.07 — Supervised host loops with readiness, liveness, heartbeat, concurrency bounds, cancellation, graceful drain and crash recovery.

**Required adversarial tests**

- Kill each worker between claim, side effect, commit, acknowledgement and checkpoint.
- Duplicate, reorder, delay and replay messages; verify inbox dedupe and no lost outbox intent.
- Lease expiry and stale worker writes; prove fencing rejects stale owner even when process resumes.
- Timer/deadline/signal/approval/compensation races on both database engines.
- Provider lost acknowledgement; prove state remains indeterminate until reconciliation.

**Exit criteria**

- All required loops are supervised in the host and expose readiness/health.
- Live PostgreSQL/MySQL cross-adapter test suite passes.
- Multi-process crash/duplicate/lease/fencing tests pass with event/audit evidence.

### KF14 — AI agents, tool governance, retrieval and model execution

**Objective:** model-generated intent never bypasses human/application authorization, tool policy or tenant isolation.

**Work packages**

- KF14.01 — Define agent run state, model/provider identity, prompt/template version, policy version, budget and trace/audit linkage.
- KF14.02 — Tool manifest includes immutable name/version/schema, side-effect class, capability, approval requirements, timeout, payload limits and idempotency contract.
- KF14.03 — Authorize every tool call against authenticated principal, tenant, agent, workflow and current policy; model output is untrusted input.
- KF14.04 — Durable tool idempotency must use KF07 atomic mutation/receipt semantics. The current local single-flight cache is not a production mechanism.
- KF14.05 — Tool timeout/cancellation semantics must distinguish cancelled-before-effect from possibly-running/indeterminate. A synchronous handler that blocks an async runtime cannot be safely “timed out” by merely dropping its future.
- KF14.06 — Retrieval enforces tenant ACL at both candidate generation and final materialization; caches partition by tenant, policy and corpus/version; deletion/retention propagates to embeddings and indexes.
- KF14.07 — Model gateway supports provider allowlists, data residency/retention policy, bounded context/output, request/response redaction, budget enforcement and fallback policy.
- KF14.08 — MCP or external tool bridge uses authenticated transport, explicit tool exposure, schema validation, capability allowlist and replay-safe correlation.

**Required adversarial tests**

- Prompt injection in retrieved documents/tool outputs; unauthorized tool names/arguments; malformed model JSON and oversized outputs.
- Cross-tenant retrieval/cache/idempotency collisions; policy change during a running agent.
- Duplicate tool calls, conflicting reuse of idempotency key and provider acknowledgement loss.
- Sandbox escape/resource exhaustion, timeout with still-running handler and tool version rollover.
- Data deletion across source, chunk store, vector index, cache, logs and model-provider retention boundary.

**Exit criteria**

- Tool access is default-deny and policy checked immediately before execution.
- Durable idempotency/audit for side-effecting tools passes KF07 semantics.
- Retrieval isolation and deletion are proven using hostile cross-tenant tests.
- Token/cost budgets and rate limits cannot be bypassed through retries or tool recursion.

### KF15 — Release trust, signing, provenance, SBOM and installer safety

**Objective:** only verified, policy-compliant artifacts can be installed, activated or rolled back.

**Work packages**

- KF15.01 — Define release manifest schema: artifact digests, platform/architecture, version, dependencies, migration compatibility, required runtime generation, SBOM, provenance and signature references.
- KF15.02 — Build provenance binds source revision, build environment/toolchain, dependencies, build steps and artifact digests; release signing key is isolated from build workers.
- KF15.03 — SBOM generation, license policy, vulnerability scan and exception expiry are release gates.
- KF15.04 — Signature verification pins approved algorithms/roots and handles key rotation/revocation/expiry/rollback protection.
- KF15.05 — Installer transaction: preflight, privilege boundary, staging, atomic activation, health verification, rollback and durable install journal.
- KF15.06 — Uninstaller removes owned files/services/configuration while preserving user data by explicit policy; safe repair/upgrade and interrupted install recovery.
- KF15.07 — Release channels, staged rollout, promotion approvals and immutable evidence retention.

**Required adversarial tests**

- Tampered manifest/artifact/SBOM/provenance, wrong platform, expired/revoked key, downgrade and dependency substitution.
- Interrupted install at every transaction point; rollback after health-check failure; reboot mid-upgrade.
- Clean Windows/Linux images, least-privilege users, offline install, proxy/TLS failure and disk exhaustion.
- Uninstaller path traversal, symlink/reparse-point attacks and preservation of unrelated/user data.

**Exit criteria**

- Independent verifier rejects tampering and unauthorized rollback.
- Signed, reproducible/attested artifacts and SBOMs are retained with the release.
- Installer/uninstaller/repair/rollback pass clean-machine and crash-injection tests.

### KF16 — Control plane, fleet governance and infrastructure orchestration

**Objective:** fleet desired state is reconciled safely by authenticated, fenced controllers with observable convergence.

**Work packages**

- KF16.01 — Define desired/observed state models, versioned specs, reconciliation ownership and drift semantics.
- KF16.02 — Controller leases and resource-scoped fencing; split-brain controller must not mutate after lease loss.
- KF16.03 — Inventory/identity registration, attestation and secure node bootstrap; no self-asserted privileged node identity.
- KF16.04 — Rollout state machine: canary, waves, health gates, pause, abort, rollback and manual approval.
- KF16.05 — Secrets/config distribution with envelope encryption, least-privilege delivery, rotation and revocation.
- KF16.06 — Fleet policy, quotas, placement constraints, failure domains and multi-region behavior.
- KF16.07 — Control-plane API authorization, audit, rate limiting, replay and offline/partition behavior.

**Required adversarial tests**

- Network partition/split brain, leader loss, delayed stale controller, duplicate commands and out-of-order observations.
- Node identity spoofing, replayed bootstrap token and revoked certificate.
- Canary failure, partial rollout, control-plane outage and rollback during migration.
- Cross-tenant fleet command, policy downgrade and secret access outside target scope.

**Exit criteria**

- Multi-controller tests prove stale controllers cannot mutate resources.
- Rollout/rollback converges or halts safely under partition and partial failure.
- Every privileged operation is authenticated, authorized and auditable.

### KF17 — Immutable runtime generations, no-rebuild evolution and cutover

**Objective:** runtime upgrades are explicit immutable generations with deterministic compatibility, atomic activation and safe rollback.

**Work packages**

- KF17.01 — Resolve the missing build plane first: restore the exact `crates/build` source or approve a retirement/migration ADR that updates every workspace/dependency/example/xtask/lockfile consumer. Do not fabricate the crate.
- KF17.02 — Define immutable generation manifest with runtime, schema, module, policy, adapter and compatibility digests.
- KF17.03 — Separate build-time compilation/linking from runtime activation; prove which changes require rebuild and which are data/config/module updates.
- KF17.04 — Shadow/prepare generation, validate health and compatibility, then switch through a fenced atomic activation record.
- KF17.05 — Handle in-flight requests/jobs/workflows, pinning and drain semantics across generations.
- KF17.06 — Rollback must restore a compatible prior generation without rolling back monotonic fences, audit sequences or irreversible external side effects.

**Required adversarial tests**

- Concurrent activation, stale activation owner, crash before/after pointer swap and restart.
- In-flight long requests/jobs/workflows while old and new generations coexist.
- Schema backward/forward compatibility and rollback after partial data migration.
- Prove “no rebuild” with independent clean build and artifact inspection, not comments or counters alone.

**Exit criteria**

- Build plane integrity is restored and native workspace closure passes.
- Generation manifests are immutable and signed; activation is atomic and fenced.
- No-rebuild claims are bounded, independently reproducible and verified for every claimed change category.

### KF18 — WASM extension ecosystem, Component Model, ABI and SDK

**Objective:** extensions are portable, capability-limited, resource-bounded, versioned and safely upgradeable.

**Work packages**

- KF18.01 — Freeze WIT world/interface definitions and compatibility policy; generate bindings from one canonical source.
- KF18.02 — Define ABI versioning, capability negotiation, host-call errors, resource handles and memory ownership.
- KF18.03 — Runtime sandbox: fuel/instruction budget, memory/table bounds, wall-clock budget, cancellation, filesystem/network deny-by-default and host-call quotas.
- KF18.04 — Signed module manifest binds module digest, WIT/ABI, required capabilities, publisher identity and runtime compatibility.
- KF18.05 — SDK: safe wrappers, generated clients, conformance fixtures and deterministic test host.
- KF18.06 — Extension lifecycle: install, verify, stage, activate, revoke, quarantine and remove; pinned workflow/runtime generation compatibility.

**Required adversarial tests**

- Hostile guest infinite loop, memory/table exhaustion, stack growth, trap, malformed component and forged capability.
- ABI/WIT skew, missing/extra fields, unknown enum, resource handle misuse and guest reentrancy.
- Module tampering, signing-key revocation, rollback and cross-tenant host resource access.
- Cancellation and host shutdown while guest holds resources.

**Exit criteria**

- All supported targets compile; WIT/ABI fixtures pass across supported versions.
- Resource limits are enforced under hostile guest tests.
- Modules are verified before load and only receive explicitly granted host capabilities.

### KF19 — Enterprise data platform, lineage, governed retrieval, CDC and deletion

**Objective:** every governed data object has traceable origin, authorized use, retention policy and verifiable deletion propagation.

**Work packages**

- KF19.01 — Replace process-local lineage/retention/deletion state with durable, tenant-scoped repositories and append-only evidence.
- KF19.02 — Define data catalog and lineage graph: source, transformation, model/index, export, sink, owner, classification and retention/legal hold.
- KF19.03 — CDC capture uses transaction log/outbox semantics, ordering/checkpoints, schema evolution and replay-safe consumers.
- KF19.04 — Governed retrieval enforces source ACL, purpose, classification, residency and retention on every candidate and final fetch.
- KF19.05 — Deletion state machine: request, authorization, legal-hold evaluation, tombstone, sink fan-out, retries, verification, exception and signed completion receipt.
- KF19.06 — Data export and subject access must be scoped, encrypted, time-limited, watermarked/audited and resumable.
- KF19.07 — Maintain lineage and deletion proof independently of the data being deleted, with privacy-safe identifiers and tamper evidence.

**Required adversarial tests**

- Crash after source deletion but before index/cache/export deletion; restart and complete fan-out.
- Late CDC event resurrecting deleted data; stale consumer checkpoint; duplicate delete request.
- Legal hold racing with deletion; retention expiry under clock skew.
- Cross-tenant search, embedding/cache collision, export URL leakage and unauthorized materialization.
- Backup/replica/search-index deletion evidence and restore behavior after deletion tombstones.

**Exit criteria**

- No authoritative lineage/retention/deletion state exists only in process memory.
- Every data sink is registered, checkpointed and covered by deletion conformance fixtures.
- Deletion receipt proves every required sink reached the policy-defined terminal state.

### KF20 — Observability, performance, capacity and cost governance

**Objective:** production health and economics are measurable, alertable and bounded under load.

**Work packages**

- KF20.01 — Define metric/tracing/logging/audit taxonomy, semantic conventions, cardinality budget and tenant-safe dimensions.
- KF20.02 — Instrument critical paths: request, transaction, query, pool, cache, queue, job, workflow, tool/model, adapter, control plane, runtime generation and data deletion.
- KF20.03 — Distinguish `NoData`, healthy, at-risk, breached and stale telemetry. Missing telemetry is never healthy. Ensure alert rules explicitly alert on `eghil_slo_data_available == 0`.
- KF20.04 — SLOs include measurement window, population, burn-rate alerting, exclusions, error budget and owner/runbook.
- KF20.05 — Benchmark service-level p50/p95/p99, throughput, saturation, queue delay, DB time, memory, CPU, GC/runtime and cost per business operation.
- KF20.06 — Capacity model and load shedding: admission control, queue bounds, backpressure, concurrency limits and graceful degradation.
- KF20.07 — Cost metering by tenant/product/workflow/model/provider, with reconciliation to provider invoices and cardinality-safe aggregation.
- KF20.08 — Runbooks, dashboards, on-call alerts, retention, access control, incident timelines and game days.

**Required adversarial tests**

- Missing/stale telemetry, exporter outage, clock skew, dropped spans, metric cardinality explosion and tenant label injection.
- Load/soak/spike/saturation tests with queue growth, pool exhaustion and backpressure.
- Alert delivery failure, dashboard query timeout and telemetry pipeline restart.
- Compare metering to injected known usage and external provider bills; prove retry loops do not double-charge or erase usage.

**Exit criteria**

- Every critical service has owned SLOs, dashboards, alerts and tested runbooks.
- Missing telemetry pages the owner; NoData is never presented as Met.
- Capacity/performance results include workload, environment, sample size, confidence and p50/p95/p99/throughput.
- Tenant cost accounting is reconcilable and does not expose another tenant's usage.

## 6. Cross-phase verification gates

A KF can be accepted only when all applicable gates below have evidence attached to the phase's immutable evidence bundle.

| Gate | Minimum evidence |
|---|---|
| Repository integrity | exact source revision or artifact digest; workspace/member/dependency closure; no unreviewed missing packages |
| Native Rust | pinned toolchain metadata, `fmt --check`, workspace/all-targets/all-features `check`, tests, doc tests and Clippy with warnings denied |
| DB matrix | clean install, supported upgrades, rollback/forward repair, PostgreSQL and MySQL live runs, restricted principals, RLS, query plans and lock/race tests |
| Adapter contracts | shared fixtures executed against every supported adapter with documented deviations |
| Security | threat model, permission matrix, secret scan, dependency review, tenant isolation, auth/revocation and negative adversarial tests |
| Multi-process resilience | process kill, duplicate/replay, lease expiry, stale fence, network partition, broker/provider ambiguity and restart/recovery |
| Performance | repeatable workload, environment inventory, p50/p95/p99, throughput, saturation, resource use and cost unit metrics |
| Operations | dashboards, alert rules including missing data, runbooks, backup/restore, rollback, incident and disaster-recovery exercises |
| Supply chain | SBOM, provenance, signatures, trusted verifier output, vulnerability disposition and immutable artifact digests |
| Governance | phase owner, reviewer, risk acceptance/expiry, signed evidence index and explicit go/no-go decision |

### Required Rust native qualification commands

Run only after the missing build-plane/workspace issue is resolved and the Rust 1.92 toolchain is available:

```bash
cargo +1.92.0 metadata --locked --format-version 1
cargo +1.92.0 fmt --all -- --check
cargo +1.92.0 check --workspace --all-targets --all-features --locked
cargo +1.92.0 test --workspace --all-features --locked
cargo +1.92.0 clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo +1.92.0 test --workspace --doc --all-features --locked
```

Run the equivalent target-specific checks for WASM and standalone consumer fixtures. Run database conformance in a disposable environment that records exact engine versions and configuration.

## 7. Immediate execution backlog

The following order is mandatory because later work depends on earlier transaction and authority guarantees.

| Priority | Work item | Why it blocks later phases | Acceptance evidence |
|---|---|---|---|
| P0 | Restore `crates/build` exactly or approve a complete retirement/migration ADR | Workspace cannot be qualified; KF17 build/no-rebuild semantics are unproven | Cargo metadata succeeds locked; all references reconciled; no placeholder |
| P0 | Install/use pinned Rust 1.92.0 toolchain in CI and developer qualification environment | Rust modifications and existing crates cannot be natively tested | All native workspace gates execute and publish logs |
| P0 | Close KF06 blockers: PG/MySQL recovery commit stores, supervised workflow loops, adapter fixture corpus and CONT-06 | KF13 relies directly on workflow correctness and host ownership | KF06 closure audit accepted by release owner with live evidence |
| P0 | Replace KF07 check-then-store idempotency with transaction-bound atomic contract | Duplicate mutations and lost-ack uncertainty | Parallel multi-process PostgreSQL/MySQL fault-injection suite |
| P0 | Dual-DB migration and tenant-isolation conformance | Every later phase depends on persistence integrity | Restricted-principal RLS and MySQL isolation matrix |
| P1 | Complete KF09/10 identity and tenant authority | Required to scope every public and background action | Revocation/delegation/tenant adversarial suite |
| P1 | Complete KF12 adapter contracts and lifecycle | Prevents vendor-specific semantics being mistaken for common guarantees | All provider contract suites pass |
| P1 | Complete KF11 ingress ordering and validation | Public surface must not bypass authority and scope | Mounted host + fuzz + API contract results |
| P1 | Complete KF13 durable host loops and saga recovery | Enables dependable asynchronous and agent actions | Crash/replay/fence/recovery tests on both databases |
| P1 | Complete KF14 durable tool/model governance | Agents must not become an alternate privileged execution plane | Cross-tenant prompt/tool/provider adversarial suite |
| P1 | Establish KF15 signed release chain | Required before fleet/runtime/extension activation | Independent verifier + clean-machine installer/rollback evidence |
| P2 | Complete KF16 fleet reconciliation and KF17 immutable generation/cutover | Production orchestration and safe evolution | Multi-controller split-brain and generation cutover tests |
| P2 | Complete KF18 WASM sandbox and KF19 governed data lifecycle | Extension and data compliance risk | Hostile guest and full deletion-propagation evidence |
| P2 | Close KF20 production SLO, capacity and cost gates | Determines sustainable service operation | Load/soak/capacity and alert/runbook evidence |

## 8. Release decision policy

- `SOURCE_PRESENT` means code exists. It does not mean feature complete.
- `SOURCE_HARDENED` means a bounded source defect was changed and a regression test was added. It does not mean native test passed.
- `NATIVE_GREEN` requires the pinned compiler/test/lint/doc-test gates.
- `INTEGRATION_GREEN` requires live adapters/databases and cross-process tests.
- `PRODUCTION_QUALIFIED` requires security, resilience, performance, operations and release evidence.
- `ACCEPTED` requires named engineering and release owners to sign the evidence bundle.

A phase must remain blocked when any mandatory gate is unavailable or unexecuted. Do not convert “not tested” into “passed”, do not count source line/test-function totals as progress, and do not infer production readiness from documentation or static guards.

## 9. Current status snapshot

| Item | Status |
|---|---|
| Source archive inspected | Yes |
| Git ancestry available | No — ZIP contains no `.git` directory |
| Root workspace closure | Blocked — missing `crates/build` |
| Rust 1.92 native toolchain | Unavailable in this execution environment |
| Python guard suite | 101/101 passed |
| KF06 closure | `NOT_ACCEPTED_BLOCKED` |
| KF14 source hardening | Implemented locally; native tests not run; durable adapter absent |
| KF20 SLO no-data correction | Implemented locally; native tests not run |
| KF07–KF20 overall | `IN_PROGRESS — NOT RELEASE-QUALIFIED` |

**No claim is made that KF07, KF08, … KF20 have been completed.** The next safe execution step is to repair workspace integrity and establish a native CI/test environment, while parallelizing database and KF06 closure work with clear dependency ownership.
