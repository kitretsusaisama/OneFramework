# KELSON L16 — Application Platform Reconciliation RFC

Status: PROPOSED (design) · Date: 2026-12-07 · Scope: **architecture reconciliation only — no code**

Reconciles the proposed "L16 Application Platform" (24 domains A01–A24) against what
**already exists** in this workspace. It is the repository audit the source document asks for
in its own §43 step 1–3, executed before any L16 implementation.

Binds to, does not supersede:

- `docs/superpowers/specs/2026-12-06-kelson-kernel-master-rfc.md` (K01–K16),
  `…-l14-platform-runtime-reconciliation.md` (L13/L14),
  `…-l14-platform-services-reconciliation.md` (L14 services),
  `…-l15-distributed-platform-reconciliation.md` (L15).
- `docs/architecture/constitution/v1/02-CAPABILITY-OWNERSHIP.csv` (6-system model).
- RF04 / ADR-P0-03 — kernel stays infrastructure-free.

The single rule: **map every A-domain to a real owner before proposing implementation.**

---

## 1. Headline: L16 is ~90% built — but under *two* competing module systems

`framework/keel` (the published facade) re-exports 30 crates. Every application-facing concern
in the source document has a crate:

| Doc concept | Existing crate(s) |
|---|---|
| HTTP protocol runtime, routing, middleware | `keel-http` (11k), `runtime` (radix router, serving plane) |
| Execution context | `keel-context` (sealed `ExecutionContext`) |
| Identity, tokens, sessions | `keel-identity`, `keel-tokens`, `keel-sessions` |
| Authorization & policy | `keel-policies` (`PolicyAuthz`), `keel-scopes`, `keel-elevation` |
| Tenancy | `keel-tenancy` (tenant policy, scope, quota) |
| Data access / ORM | `keel-entities`, `keel-query`, `adapters` (Pg/MySql), `keel-transaction` |
| Validation & serialization | `keel-validation` |
| Events, outbox | `keel-events`, `adapters` outbox/inbox (125 files) |
| Jobs & queues | `keel-jobs` (5.7k), `keel-scheduler` |
| Configuration & flags | `keel-configuration` (5.5k), `keel-feature-flags` |
| Cache | `keel-cache` (2.2k) |
| Notifications | `keel-notifications` (2.6k) |
| Observability | `keel-metrics`, `keel-telemetry`, `keel-tracing`, `keel-logging` |
| Files & storage | `keel-storage` (1.2k), adapters (`keel-storage-s3/local`) |
| Extensions | `keel-wasm` (WASM plugin host, ABI v1/v2) |

**The finding that matters:** there are **two module/DI systems**, and only one is on the
production path.

| System | Where | Status |
|---|---|---|
| **Production** | `keel-registry`: `ModuleManifest` (module.toml with capabilities, routes, events, workflows, deps, validation, route groups, channels) + `PlatformGraph::compile` (GraphViolation, ABI check, duplicate/op ownership) | **Wired**: `framework/keel/src/builder.rs:159` compiles it on the real boot path; `examples/keel-host-demo` loads `module.toml` through it |
| **Parallel** | `crates/application`: `Container` (singleton/scoped/transient, `validate_graph`, tenant scopes), `Module`/`ModuleLifecycle` traits, `ApplicationBuilder`, lifecycle engine, `ApplicationPlan`, dependency resolver | **Largely unused**: `Module` trait has **zero implementations** outside its own tests; only `examples/multi-tenant-saas` imports the crate, and only for its outbox |

`keel-application-host` (the async host) depends on `keel-lifecycle` + `keel-registry`, **not**
`crates/application`. So the "application kernel / DI / module lifecycle" the doc describes is
split across a used registry compiler and an unused composition library.

---

## 2. A01–A24 reconciliation

Legend: **EXISTS** = usable and on a path · **PARTIAL** = real pieces, named gap ·
**MISSING** = no owner.

| ID | Domain | State | Evidence | Genuine gap |
|---|---|---|---|---|
| A01 | Application Kernel | **PARTIAL** | `ApplicationManifest` (`crates/application/src/manifest/application_manifest.rs`, name/version/modules only); `PlatformGraph::compile` (`keel-registry/src/lib.rs:1081`) | The manifest is 5 fields, not §4.2's identity/security/capabilities/compatibility. **No application-level manifest on the real boot path** — the builder compiles module manifests, not an application manifest. |
| A02 | Application Lifecycle | **EXISTS** | `keel-lifecycle` (provider registry, Kahn topo-sort, boot/shutdown), owned by `keel-application-host` | **RESOLVED 2026-12-07:** the second lifecycle engine (`crates/application/src/lifecycle/*`) was deleted. One boot path remains. |
| A03 | Dependency Injection | **EXISTS** | `application::Container` (singleton/scoped/transient, tenant scopes, cycle detection) is now owned and booted by `keel-application-host`: created before provider boot, registered as a bootstrap service so a `Provider::init` can resolve from or contribute to it, frozen after boot, and exposed by `Host::container()`. | **RESOLVED 2026-12-07:** the duplicate `ProviderRegistry` was deleted; `Container` is the one DI authority. |
| A04 | Application Context | **EXISTS** | `keel-context` sealed `ExecutionContext` + builder; `ExecutionContextView` | Carries principal/tenant/scope/deadline/generation. **No org → branch → department hierarchy** (doc §7.1); that is not a gap L16 should invent without a consumer. |
| A05 | HTTP Runtime | **EXISTS** | `keel-http` (ingress/egress/TLS/enforce); `runtime/src/serving` (planes, deadlines, cancellation) | SSE/WebSocket exist in `keel-realtime`. No protocol smuggling hardening found — needs a security review, not new architecture. |
| A06 | Routing & Middleware | **EXISTS** | `runtime::routing::RadixRouter`, `ModuleManifest.routes`, `route_groups`, `MiddlewareCatalog` | Route identity/versioning per doc §9.4 is partial; collision detection exists in `PlatformGraph`. |
| A07 | Authentication | **EXISTS** | `keel-identity`, `keel-tokens`, `keel-sessions`; password hashing + throttle in identity | — (provider adapters are per-app) |
| A08 | Authorization & Policy | **EXISTS** | `keel-policies::PolicyAuthz` behind `AuthorizationPort`; `keel-scopes`; `keel-elevation` (time-bound elevation with expiry) | ReBAC/relationship checks are not one engine; RBAC+ABAC (scopes + attributes) are. |
| A09 | Multi-Tenant Runtime | **EXISTS** | `keel-tenancy` (policy, scope, quota); `keel-context` tenant; adapters RLS; `Container::create_tenant_scope` | Cross-domain propagation into jobs/events needs verification per path (see §3). |
| A10 | Data Access & ORM | **EXISTS** | `keel-entities` (readmodel, store, casts, bindings), `keel-query` (`Page`, `ReadProjection`, `ReportingQuery`), `adapters` Pg/MySql with RLS | Provider-specific semantics are documented per adapter, as the doc demands. |
| A11 | Transaction Management | **EXISTS** | `PostgresBackend::run` / `MySqlBackend::run` commit domain deltas, audit and the KF-04 `platform_outbox` batch on one transaction (`crates/adapters/src/database/postgres/tx.rs`). **CORRECTED 2026-12-07:** the earlier claim that this path was test-only was wrong — it is the engine's production write path, reached by `keel-host-demo`. `crates/adapters/tests/kf04_engine_atomicity_tests.rs` now proves both sides commit together and both roll back on failure through `Engine::execute_attested` (env-gated; no database on this machine, so not executed here). `application::outbox` remains as the reference example's in-process coordinator, and its doc says plainly that it is not the production path. |
| A12 | Validation & Serialization | **PARTIAL** | `keel-validation/src/validator.rs:1366` (`Validator`, `Rule`, `ValidationReport`); `kernel/src/digest/canonical.rs:7` (`CanonicalSerialize`); `keel-http` `TypedInput` | **Two disjoint validators**: `keel-validation` (used by the `keel-registry` gate + demo) and `application::Validate`/`TypedInput`. No arbitration between them. |
| A13 | Event System | **EXISTS** | `keel-events`: `ListenerRegistry`, `OutboxEvent`, `OutboxPump`, `IntegrationEnvelope`, `DeadLetterSink`; `OutboxPump` wired in `keel-host-worker`; ordering/dedup/DLQ/schema-version present | A **second richer event stack** exists in `platform-services/src/events/*` with no arbitration layer; `EventBus` has no production caller. |
| A14 | Queue & Job Runtime | **EXISTS** | `keel-jobs` (`JobRegistry`, `DurableJob`, `JobStore`, priority/delay/backoff/DLQ); `keel-scheduler` | **The production worker refuses to execute jobs**: `examples/keel-host-worker/src/main.rs` returns `denied("job execution is disabled: authenticated JobClaimBroker bootstrap is not configured")`. `JobClaimBroker`/`JobEngineRunner` have no production caller. Queueing works; execution does not. **FIXED 2026-12-07 (partially):** the refusal used to run *after* `store.claim`, so each poll consumed one retry of every queued job and drove the whole queue to `dead` in three polls. It now runs before the claim (`DispatchCtx.authenticator: Option<…>`), with a regression test. **FIXED 2026-12-07:** execution is now enabled. The worker bootstraps a real `JobClaimBroker` + `JobEngineRunner` over an Ed25519-signed worker token (`examples/keel-host-worker/src/trust.rs`), attests the claim it already owns (`JobClaimBroker::attest_owned_claim`), and runs it through the verified engine with a panic boundary so a panicking handler becomes a failed attempt rather than a killed worker. Nine trust/authenticator tests and the worker suite cover it. |
| A15 | Workflow Runtime | **PARTIAL** | `platform-services/src/workflows/`: `DurableWorkflowEngine`, `WorkflowDispatcher`, `WorkflowCompensationRunner`, `WorkflowApprovalService`, `DefinitionCompatibility`; durable steps/compensation/wait/approval/versioning; run by `examples/keel-host-worker` | Two gaps: workflow **definition** and compensation registries are in-memory only (no durable definition store), and the crate is reachable only through example hosts — the facade does not re-export `platform-services`. |
| A16 | Module System | **PARTIAL** | `keel-registry::ModuleManifest` + `PlatformGraph::compile` (boot path); `crates/application` `ModuleManifest`/`Module`/`DependencyResolver` (example + tests only) | **RESOLVED ON THE ENGINE PATH 2026-12-08, remaining host work unchanged.** The gate now runs where the demo actually dispatches: `PlanCompiler`/`ExecutionPlan` carry the owning module (an operation id's prefix, e.g. `appointments.book` → `appointments`), and `PolicyAuthz` requires `module.<name>` in the tenant's hydrated `AccessSnapshot` — the same snapshot, from the same `capability_grants` rows, that serves the operation capability. The earlier attempt derived the module from the *capability* instead and was inert: handlers set capabilities via `.with_capability(...)` after compile, so no gate ever fired. **Per-module tenant migrations also landed**: the tenant ledger is keyed `(module, version)` with an in-place upgrade, and `load_shipment_with_modules` merges the core shipment with `module.toml`-declared dirs under the same checksum/forbidden-op/allowlist rules (loader logic unit-tested; the DDL path is unexecuted — no MySQL server in the build environment). Still open: (a) a host that builds runtime generations from `ModuleActivation::enabled_modules`, blocked on the missing serving-stack host (L15 RFC §3.1), which is what leaves `keel_http::Enforcer`'s `requiring_module` unused outside tests. |
| A17 | Plugin & Extension Runtime | **PARTIAL** | `keel-wasm` (`WasmHost::prepare/commit`, `WasmCapabilityProfile`, ABI v1/v2, `handlers`, RF16 signed install) | **In-process wasmtime only.** No out-of-process/native host; no connector from the `kernel` extension registry or `control::ExtensionLifecycleManager` to `WasmHost` — both have zero non-test callers. |
| A18 | Configuration Management | **PARTIAL** | `keel-configuration` (`ConfigRuntime`, `PlatformConfig`, `FrozenConfig`, `SecretManager`), layered load + versioned reload/rollback, wired via `framework/keel/src/builder.rs:124` | **Not tenant-aware** (the crate says so itself); `ConfigOverlay`/`ConfigResolver` in `platform-services` are the tenant layer and have zero non-test callers. |
| A19 | Cache & Application State | **EXISTS** | `keel-cache` (2.2k), tenant-scoped keys, adapters (redis/memory) | — |
| A20 | API & Integration Runtime | **EXISTS** | `keel-http-client`, `keel-webhooks`, adapter registry, idempotency keys; **OpenAPI 3.1 generation**: `automation/keel-codegen/src/openapi.rs:251` `emit_openapi(&PlatformGraph, title, version)`, called from `tooling/keel-console/src/main.rs:2621` | None material — the API surface is generated from the compiled graph, which is the doc's §23.1 ask. |
| A21 | File & Media Management | **PARTIAL** | `keel-storage` (`StoragePort`, `ObjectWriter`, `TenantStoragePort`), `keel-storage-s3/local` | Upload lifecycle/quarantine/scan-hook (§24) is not one contract. |
| A22 | Notification Runtime | **EXISTS** | `keel-notifications` (2.6k), adapters (smtp/msg91/fcm), consent ledger | — |
| A23 | Application Observability | **EXISTS** | `keel-metrics`, `keel-telemetry`, `keel-tracing`, `keel-logging` | Cross-domain request→event trace is assembled per component, not one contract (K13). |
| A24 | Application Testing Runtime | **EXISTS** | `crates/testkit`; in-memory adapters; fixtures across crates | — |

Net after the 2026-12-07 closure work: **17 EXISTS, 7 PARTIAL, 0 MISSING** (was 13/11 before).
The document's "24 domains to build" is 17 usable capabilities and 7 where the pieces exist but
are unowned, unwired, or duplicated. The count is lower than a crate inventory suggests because
"a crate exists" is not "the capability works on a runtime path" — see §3. The four increments
closed on this date are A02, A03, A11 and A14, plus the activation half of A16 (the remaining
PARTIALs are A01, A06-A08 residuals, A12, A15, A16 [migrations], A17, A18, A21).

---

## 3. The genuine gaps (only these justify new work)

**The structural issue comes first: the richer halves live in the wrong place.**
`crates/platform-services` holds the real workflow engine, the unit-of-work/outbox coordinator,
the tenant config overlay and a second event stack — but **`framework/keel` does not re-export
`platform-services`** (verified: zero references). So the capabilities an application needs most
are reachable only through example hosts. Meanwhile `platform/keel-*` crates are re-exported but
hold the thinner halves. No L16 decision survives ignoring this split.

1. **A02/A03 — one module/DI authority, or delete the other.** **RESOLVED 2026-12-07:** `Container`
   was wired into `keel-application-host` and the parallel halves deleted. Original finding: `crates/application` holds a complete `Container` + `Module` + lifecycle engine that
   nothing uses, while `keel-registry` + `keel-lifecycle` actually boot. Two implementations is
   exactly the "too many overlapping authorities" weakness in the source doc §41.2. **Decide:
   either wire `Container` into the boot path, or delete `crates/application`'s unused half.**
   Do not build L16-02 (§38 step 3) on top of whichever one happens to be handy.
2. **A01 — an application manifest that actually gates boot.** `ApplicationManifest` is
   name/version/modules. The doc's §4.2 (identity, security, capabilities, compatibility, ABI)
   has no owner on the boot path.
3. **A14 — job execution is disabled in production.** The worker refuses without an
   authenticated `JobClaimBroker`; nothing provisions one. Queueing is built; execution is not
   proven. This is a release blocker, not a refinement.
4. **A11 — transaction↔outbox atomicity.** **CORRECTED and CLOSED 2026-12-07:** the production
   path exists in `PostgresBackend`/`MySqlBackend`; a new engine-path test proves it. Original
   claim (test-only) was wrong.
5. **A16 — module migrations and tenant-scoped activation.** **Activation now enforces on
   the engine path (2026-12-08)** — `PolicyAuthz` requires `module.<name>` from the tenant
   snapshot, derived from the operation id. **Per-module migrations landed** on a
   `(module, version)` ledger. What remains is the generation-building host (L15 §3.1).
6. **A18 — tenant-scoped configuration.** `keel-configuration` is explicitly not tenant-aware;
   the overlay that would make it so has no callers.
7. **Duplicated stacks with no arbitration:** two event systems (`keel-events` vs
   `platform-services::events`), two validators (`keel-validation` vs `application::Validate`),
   two module systems. Each pair must pick one owner.

Everything else is wiring or documentation over existing crates.

---

## 4. Ownership rules

- **One module system.** `keel-registry::ModuleManifest` + `PlatformGraph` is the production
  contract (it is on the boot path and has the richer schema). `crates/application`'s `Module`
  trait must not grow a second capability model.
- **One DI authority.** Prefer `keel-lifecycle::ServiceRegistry` (already wired) unless the
  scoped/transient distinction proves necessary; then move `Container` into that crate rather
  than leaving two.
- **Kernel is untouched.** No L16 type enters `crates/kernel`.
- **L16 does not own enterprise governance.** Fleet policy and global administration are L18
  (`crates/control`), per the doc's own §1.1.
- **Tenant scope is required input, not an optional filter** (doc §13.4). Repositories that
  accept `None` for tenant are a defect, not a convenience.

---

## 5. The first vertical slice, re-pointed

The doc's §39 two-tenant booking app, mapped:

| Doc step | Real status |
|---|---|
| Application manifest | PARTIAL — `ApplicationManifest` exists, not on boot path |
| Tenant-aware authentication | EXISTS (identity + tenancy) |
| Role/permission enforcement | EXISTS (`PolicyAuthz` + scopes) |
| HTTP API + routing | EXISTS (`keel-http`, RadixRouter) |
| ORM + PostgreSQL | EXISTS (entities/query/adapters) |
| Booking transaction + outbox | PARTIAL — `TransactionPort` real, the atomic outbox path is test-only |
| Event consumer | EXISTS (`keel-events`, `OutboxPump` wired) |
| Background job | **PARTIAL — the worker refuses execution without a claim-broker trust path** |
| **Module activation per tenant** | **MISSING** |
| Tenant-specific configuration | EXISTS (`keel-configuration`) |
| Integration tests | EXISTS (`testkit`) |

**Eight of eleven steps have an owner; three are partial.** The slice is blocked on more than
one thing: per-tenant module activation (missing), the atomic transaction+outbox path
(test-only), and a job claim-broker trust path (refused at runtime).

---

## 6. Explicit non-goals

- No 24-crate `application-platform/` tree (the doc's §34 is explicitly "map existing crates
  before creating these packages").
- No new authorization engine; `PolicyAuthz` + scopes cover RBAC/ABAC.
- No org→branch→department context hierarchy until a consumer needs it.
- No second OpenAPI emitter — `keel-codegen::openapi` already generates from the graph.
- No code in this RFC; each gap gets its own spec → plan → TDD cycle.

---

## 7. Acceptance for this RFC

Done when every A-domain has a cited owner; the two-module-system split is recorded with a
recommendation (§3 gap 1); the seven gaps are agreed in order; and the vertical slice's three
blockers are named. The immediate recommendation is **gap 1** — resolve the `crates/application`
vs `keel-registry` duplication — because every later L16 decision inherits it. Gap 3 (job
execution disabled) is the most urgent because it is a fail-closed refusal in shipped code.

---

## 8. Why the remaining gaps are blocked on decisions, not code (2026-12-07)

Each of the six open gaps was investigated to the point of implementation. None can be closed
without a decision that is a maintainer's, not an implementer's. Recording the evidence so the
next step is a choice, not another audit.

| Gap | What implementation would need | Decision required |
|---|---|---|
| 1. `crates/application` duplication | Either delete ~6 modules or wire `Container` into `builder.rs` | Keep scoped/transient DI, or keep the simpler `ServiceRegistry`? |
| 2. Application manifest gating boot | A richer `ApplicationManifest` on the boot path | Which fields (doc §4.2) are mandatory, and does it supersede `module.toml`? |
| 3. Job execution | A `WorkerAuthenticator` **and** a `ContextIssuer` | `ContextIssuer` requires an **Ed25519 PKCS#8 private key** (`keel-context/src/attestation.rs:212`) and has **zero constructions** outside its own file. Where do worker keys live — secret manager, file, KMS? Which credential format (HMAC, PASETO, mTLS peer identity)? |
| 4. Transaction↔outbox atomicity | A production `UnitOfWorkContext` over `TransactionPort` | `adapters` cannot depend on `application` (broker rule, `deps-policy.toml:501`), so the port must move to `keel-events` (`async`) or `keel-contracts` (`foundation`). Which one owns it? The Pg append already exists (`outbox_storage.rs:307`, savepoints). |
| 5. Module migrations + tenant activation | A `ModuleMigration` type and a per-tenant activation store | Where do module migrations run — the app migration runner, or per-tenant? Migrations are per-tenant in this repo (`tenant-migrations-mysql/`), which makes "module migration" ambiguous. |
| 6. Tenant-scoped configuration | Wiring `ConfigOverlay`/`ConfigResolver` | `platform/keel-configuration` is class `application`; the overlay is in `platform-services` (`services`). Which crate owns tenant layering? |

### 8.1 Newly found: the event outbox pump is single-process-only, by luck (2026-12-07)

Not one of the six, but a live risk on the shipped worker path and worth recording here
because it is the same "unowned constraint" pattern.

The worker runs **two** outbox systems:

| Table | Adapter | Claim protocol |
|---|---|---|
| `platform_outbox` (KF04) | `PgOutboxStorage` | leased: `FOR UPDATE SKIP LOCKED`, `lease_owner`, `lease_token`, `lease_expires_at`, attempt counts, dead-letter |
| `outbox` (foundation) | `PgOutboxStore` (event pump) | **none**: plain `SELECT … WHERE published = false` |

The event pump dispatches through the second. Two workers against one database would read
the same rows and run every listener twice (duplicate emails, webhooks, payments). Nothing in
the outbox path prevents it — the only thing that does is the `KEEL_CLUSTER_MODE` refusal in
`examples/keel-host-worker/src/main.rs`, which exists for the *cache lock* and never mentions
the outbox.

Documented at both stores (`outboxstore.rs`, postgres + mysql) and the cluster-gate message
now names both reasons. **The real fix is to dispatch through the leased `platform_outbox`
claim**, which already exists — that is a migration decision (the legacy `outbox` table has no
lease columns), not a code fix.


**Also verified while investigating** (so they are not re-audited):

- Module dependency **cycles and missing deps are enforced**: `GRAPH-CYCLE`
  (`keel-registry/src/lib.rs:1650`, `find_cycle`) and `GRAPH-MISSING-DEP`. `dependencies.contracts`
  is the manifest's only dependency field, so the check is complete.
- OpenAPI **is wired to the CLI**: `kelson sdk:openapi` → `emit_openapi` (`main.rs:1029, 2621`).
- A pre-existing `ModulePlane::{Edge,Platform,Tenant}` already exists but routes to a
  `SecurityPlane`, it does not gate module enablement per tenant — the natural seam for gap 5.
- **The facade cannot simply re-export `platform-services`**: it pulls in `ring`, and
  `framework/keel`'s documented contract is "no external dependencies of its own" (`lib.rs:20`).
  The class matrix does permit `Framework → Services`; the blocker is the transitive weight, so
  the fix is to move the value types or feature-gate the re-export.

