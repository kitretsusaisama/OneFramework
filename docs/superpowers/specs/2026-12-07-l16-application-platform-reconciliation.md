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
| A02 | Application Lifecycle | **PARTIAL** | `keel-lifecycle` (provider registry, Kahn topo-sort, boot/shutdown); `crates/application/src/lifecycle/*` (state machine, engine) — **unwired** | Two lifecycle engines. The wired one (`keel-lifecycle`) is provider-oriented; the application-component one is unused. |
| A03 | Dependency Injection | **PARTIAL** | `crates/application/src/container.rs`: `Container::{singleton,scoped,transient,freeze,validate_graph,create_tenant_scope}` | Complete and tested, but **not on the boot path** and not exported by the facade root. The real app wiring is `ServiceRegistry` in `keel-lifecycle`. |
| A04 | Application Context | **EXISTS** | `keel-context` sealed `ExecutionContext` + builder; `ExecutionContextView` | Carries principal/tenant/scope/deadline/generation. **No org → branch → department hierarchy** (doc §7.1); that is not a gap L16 should invent without a consumer. |
| A05 | HTTP Runtime | **EXISTS** | `keel-http` (ingress/egress/TLS/enforce); `runtime/src/serving` (planes, deadlines, cancellation) | SSE/WebSocket exist in `keel-realtime`. No protocol smuggling hardening found — needs a security review, not new architecture. |
| A06 | Routing & Middleware | **EXISTS** | `runtime::routing::RadixRouter`, `ModuleManifest.routes`, `route_groups`, `MiddlewareCatalog` | Route identity/versioning per doc §9.4 is partial; collision detection exists in `PlatformGraph`. |
| A07 | Authentication | **EXISTS** | `keel-identity`, `keel-tokens`, `keel-sessions`; password hashing + throttle in identity | — (provider adapters are per-app) |
| A08 | Authorization & Policy | **EXISTS** | `keel-policies::PolicyAuthz` behind `AuthorizationPort`; `keel-scopes`; `keel-elevation` (time-bound elevation with expiry) | ReBAC/relationship checks are not one engine; RBAC+ABAC (scopes + attributes) are. |
| A09 | Multi-Tenant Runtime | **EXISTS** | `keel-tenancy` (policy, scope, quota); `keel-context` tenant; adapters RLS; `Container::create_tenant_scope` | Cross-domain propagation into jobs/events needs verification per path (see §3). |
| A10 | Data Access & ORM | **EXISTS** | `keel-entities` (readmodel, store, casts, bindings), `keel-query` (`Page`, `ReadProjection`, `ReportingQuery`), `adapters` Pg/MySql with RLS | Provider-specific semantics are documented per adapter, as the doc demands. |
| A11 | Transaction Management | **EXISTS** | `keel-transaction`; `adapters` outbox/inbox; `crates/application/src/outbox.rs` (`TransactionalOutboxCoordinator`, `UnitOfWorkContext`) used by `examples/multi-tenant-saas` | Saga/compensation is not one contract — workflows own that. |
| A12 | Validation & Serialization | **EXISTS** | `keel-validation`; manifest `validation: Vec<ValidationSpec>` (FormRequest wiring) | — |
| A13 | Event System | **EXISTS** | `keel-events`, `ModuleManifest.events`, outbox/inbox, dedup, ordering, DLQ | Domain vs integration event taxonomy is not one type; `keel-events` covers the runtime. |
| A14 | Queue & Job Runtime | **EXISTS** | `keel-jobs` (5.7k), `keel-scheduler` (cron, `ScheduleLock`) | Job envelope per doc §17.2 needs checking against the real type before claiming parity. |
| A15 | Workflow Runtime | **PARTIAL** | `ModuleManifest.workflows`, `WorkflowRef`; `platform-services` workflow storage with operator recovery and approval quorum | Durable step orchestration exists in the workflow storage layer; **no single `WorkflowRuntime` façade** the doc describes. |
| A16 | Module System | **PARTIAL** | `keel-registry::ModuleManifest` + `PlatformGraph::compile`, install/activation in KF19/KF20 fleet contracts | **Install ≠ activate is only proven for serving nodes**, not for application modules; tenant-scoped module activation (doc §19.4) has **no owner**. |
| A17 | Plugin & Extension Runtime | **EXISTS** | `keel-wasm`: `WasmHost::prepare/commit`, ABI v1/v2, `keel_wasm::handlers`, capability sandbox, RF16 signed install | In-process native plugins are correctly not offered. |
| A18 | Configuration Management | **EXISTS** | `keel-configuration` (5.5k, `ConfigSnapshot{version,hash}`), `keel-feature-flags` | Generations with atomic activate/rollback = K07 gap, already tracked. |
| A19 | Cache & Application State | **EXISTS** | `keel-cache` (2.2k), tenant-scoped keys, adapters (redis/memory) | — |
| A20 | API & Integration Runtime | **EXISTS** | `keel-http-client`, `keel-webhooks`, adapter registry, idempotency keys; **OpenAPI 3.1 generation**: `automation/keel-codegen/src/openapi.rs:251` `emit_openapi(&PlatformGraph, title, version)`, called from `tooling/keel-console/src/main.rs:2621` | None material — the API surface is generated from the compiled graph, which is the doc's §23.1 ask. |
| A21 | File & Media Management | **PARTIAL** | `keel-storage` (`StoragePort`, `ObjectWriter`, `TenantStoragePort`), `keel-storage-s3/local` | Upload lifecycle/quarantine/scan-hook (§24) is not one contract. |
| A22 | Notification Runtime | **EXISTS** | `keel-notifications` (2.6k), adapters (smtp/msg91/fcm), consent ledger | — |
| A23 | Application Observability | **EXISTS** | `keel-metrics`, `keel-telemetry`, `keel-tracing`, `keel-logging` | Cross-domain request→event trace is assembled per component, not one contract (K13). |
| A24 | Application Testing Runtime | **EXISTS** | `crates/testkit`; in-memory adapters; fixtures across crates | — |

Net: **18 EXISTS, 6 PARTIAL, 0 MISSING.** The document's "24 domains to build" is 18 existing
capabilities and 6 places where the pieces exist but are not unified or not wired.

---

## 3. The genuine gaps (only these justify new work)

1. **A03/A02 — one module/DI authority, or delete the other.** The single most important
   finding. `crates/application` holds a complete `Container` + `Module` + lifecycle engine that
   nothing uses, while `keel-registry` + `keel-lifecycle` actually boot. Two implementations is
   exactly the "too many overlapping authorities" weakness in the source doc §41.2. **Decide:
   either wire `Container` into the boot path, or delete `crates/application`'s unused half.**
   Do not build L16-02 (§38 step 3) on top of whichever one happens to be handy.
2. **A01 — an application manifest that actually gates boot.** `ApplicationManifest` is
   name/version/modules. The doc's §4.2 (identity, security, capabilities, compatibility, ABI)
   has no owner on the boot path.
3. **A16 — tenant-scoped module activation.** `ModuleManifest` is global; per-tenant enablement
   (doc §19.4 table) has no store. This is the one L16 gap with a clear consumer (the
   multi-tenant reference app).
4. **A15 — a workflow façade.** The storage/approval machinery exists; a single typed
   `WorkflowRuntime` contract spanning it does not.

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
| Booking transaction + outbox | EXISTS (`keel-transaction`, outbox) |
| Event consumer | EXISTS (`keel-events`) |
| Background job | EXISTS (`keel-jobs`) |
| **Module activation per tenant** | **MISSING** |
| Tenant-specific configuration | EXISTS (`keel-configuration`) |
| Integration tests | EXISTS (`testkit`) |

**Ten of eleven steps already have an owner.** The slice is blocked on exactly one thing:
per-tenant module activation.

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
recommendation (§3 gap 1); the four gaps are agreed in order; and the vertical slice's single
blocker (tenant-scoped module activation) is named. The immediate recommendation is **gap 1** —
resolve the `crates/application` vs `keel-registry` duplication — because every later L16
decision inherits it.
