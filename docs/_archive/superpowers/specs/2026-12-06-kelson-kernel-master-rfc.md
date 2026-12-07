# KELSON Kernel — Master RFC (reconciliation & boundary)

Status: PROPOSED (design) · Date: 2026-12-06 · Scope: **architecture and contracts only — no code**

This RFC reconciles the proposed "KELSON Kernel" target architecture (16 subsystems,
K01–K16) against the code that **already exists** in this workspace. It binds to,
and does not supersede:

- `docs/refactor/P0/RF04/KERNEL-OWNERSHIP.md` — `crates/kernel` is the dependency-free
  trusted primitive foundation; **no Tokio/Axum/SQLx/provider code** (test KRN-010).
- `docs/refactor/P0/RF02/ADRs/ADR-P0-03-kernel-foundation-boundary.md` — one canonical
  definition per primitive; wall-clock vs monotonic deadlines stay distinct.
- `docs/refactor/P0/RF02/ADRs/ADR-0031-AMENDMENT-fused-engine-boundary.md` — engines live
  in the fused artifact / adapter layer, never the source facade or kernel.

The single rule of this RFC: **map every K01–K16 to a real owner before proposing any
implementation.** A subsystem is not "missing" until the table shows nothing owns it.

---

## 1. The boundary (decision)

KELSON already has a layered stack. The new kernel responsibilities do **not** go into
`crates/kernel`; they land in the layers that already hold async/infra code. Three tiers:

```
┌─────────────────────────────────────────────────────────────┐
│ Application modules / controllers / jobs         (L0)        │
├─────────────────────────────────────────────────────────────┤
│ framework/keel  — public facade, builder              (L1)  │
├─────────────────────────────────────────────────────────────┤
│ platform/keel-application-host — ASYNC host: start/drain,    │
│   request pipeline, task supervision, admission       (L2)  │
├─────────────────────────────────────────────────────────────┤
│ platform/keel-lifecycle — provider registry, Kahn topo-sort, │
│   boot/shutdown (sync + async), reverse-order stop           │
│ platform/keel-context  — sealed immutable ExecutionContext   │
│ platform/keel-composition — config resolver/extensions       │
├─────────────────────────────────────────────────────────────┤
│ crates/kernel — trusted primitives, NO async/infra (RF04)    │
│   lifecycle state/transition · identity · error class ·      │
│   deadlines · cancellation · limits · extension manifest     │
├─────────────────────────────────────────────────────────────┤
│ subsystem contracts → adapters (adapters crate) → tokio/OS   │
└─────────────────────────────────────────────────────────────┘
```

Invariant: **async runtime, task supervision, admission and pipeline dispatch live at L2
(`keel-application-host`) or `keel-lifecycle`, never in `crates/kernel`.** RF04 stays true.

---

## 2. K01–K16 reconciliation

Legend: **EXISTS** = usable today (file cited) · **PARTIAL** = real pieces, named gap ·
**MISSING** = no owner.

| # | Subsystem | State | Real owner / evidence | Gap (if any) |
|---|---|---|---|---|
| K01 | Bootstrap / composition root | PARTIAL | `framework/keel/src/builder.rs` (`Keel::with_provider/with_http/with_config`), `keel-lifecycle::boot` | No feature-manifest validation stage; provider discovery is manual |
| K02 | Lifecycle management | **EXISTS** | `crates/kernel/src/lifecycle/{state,transition}.rs` (`LifecycleState`, `AppState`, `validate_transition`); `keel-lifecycle::{boot,shutdown}` async | — (add `pause/resume/reload` if needed) |
| K03 | Execution context | **EXISTS** | `platform/keel-context/src/lib.rs:126` sealed `ExecutionContext` + `ExecutionContextView` (execution_id, principal, tenant, plane, credential) | No deadline/cancellation/generation fields bound here (see K07/K08) |
| K04 | Service registry / dependency resolution | **EXISTS** | `keel-lifecycle::ServiceRegistry` + `ServiceLifetime` (Process/Application/Request/Tenant/Transaction) | Scoped containers are recorded, not yet materialized |
| K05 | Capability registry & negotiation | **PARTIAL** | `crates/kernel/src/extension/capability.rs` (`ExtensionCapability`), `infra/capability.rs` (`ProviderCapabilityProfile`) | No unified registry distinguishing compile-feature / runtime / app / execution levels |
| K06 | Policy enforcement point | **EXISTS** | `AuthorizationPort` (`platform/keel-contracts`) with production impl `PolicyAuthz`/`PolicyEngine` (`platform/keel-policies`); enforcement point in `platform/keel-http/src/enforce.rs` | Implemented: identity(401)→tenant(403)→context-build→`port.authorize`→admission(429)→dispatch, fail-closed, 7 tests. Builds `ExecutionContext` (Read profile — authorization keys on tenant+principal+capability, not profile). **Limitations (recorded, not hidden):** (a) passes `module_enabled: Some(true)` — matches the existing production caller but means per-tenant module disablement is NOT enforced here (needs the K15 module registry); (b) context is built locally per request from `GuardedPrincipal`, not yet plumbed as one shared `Extension<Arc<ExecutionContext>>` (separate K03-integration task); (c) a Command/mutation profile needs a resolved scope snapshot, so write-profile enforcement waits on scope plumbing. The old role-list `decide()`/`PolicyEvaluator` path is dead but retained as public API. |
| K07 | Configuration & generation engine | PARTIAL | `platform/keel-composition` (schema/resolver/profiles), `FrozenConfig` | No immutable `ConfigGeneration` id + atomic activation/rollback |
| K08 | Provider graph & orchestration | **EXISTS** | `platform/keel-lifecycle/src/lib.rs:589` Kahn topo-sort, cycle = boot refusal, deterministic; reverse-order shutdown | — |
| K09 | Task orchestration & supervision | **EXISTS** (unwired) | `crates/runtime/src/supervisor/mod.rs` (`TaskSupervisor`: single-run + fallible, panic isolation via inner spawn, restart budget via `CircuitBreaker`, `Notify` shutdown; 4 tests) | Capability present but no production caller yet — `serving/http.rs` and the demo still spawn bare `JoinHandle`s. Wiring is deferred until a consumer needs supervision (YAGNI). |
| K10 | Internal signals / events | PARTIAL | `keel-lifecycle` provider callbacks; `platform-services/events` for domain events | No typed `KernelSignal` contract separated from domain events |
| K11 | Error / fault / recovery coordinator | PARTIAL | `crates/kernel/src/error/classification.rs`, `error/code.rs` | Classification exists; no fault→system-reaction policy (degrade/fail-readiness) |
| K12 | Resource governance & admission | PARTIAL | `crates/kernel/src/limits/{budget,resource}.rs` | No admission controller (global+tenant budgets, cancellation-safe reservations) |
| K13 | Observability / diagnostics contracts | PARTIAL | `keel-lifecycle` diagnostics, `platform-services/events/worker`, tracing in adapters | No unified kernel dashboard/metrics contract (lifecycle, generations, admission, policy) |
| K14 | Tenant & isolation enforcement | PARTIAL | `keel-context` carries tenant; `adapters` applies RLS at DB | Kernel-side invariant that context cannot expand scope is implicit, not enforced at one point |
| K15 | Extension & module governance | PARTIAL | `crates/kernel/src/extension/manifest.rs`, `crates/control` extension registry, WASM in `keel-wasm` | No unified trust-level gate (first-party/in-process vs WASM vs sandbox) at activation |
| K16 | Shutdown & resource release | **EXISTS** | `keel-lifecycle::shutdown:938` idempotent, reverse-order, all-providers-attempted; `keel-application-host::shutdown:277` | Drain deadline / admission-closure wiring into the host |

Net (updated 2026-12-06 after K06/K09 landed): **7 exist (K02, K03, K04, K06, K08, K09,
K16), 9 partial (K01, K05, K07, K10–K15), 0 missing.** The proposal was ~60% already built
under different names; the work was *unifying and enforcing*, not greenfield. K09's supervisor
exists but is not yet wired into a production spawn site (no consumer needs it — YAGNI).

---

## 3. The genuine gaps

Only these justify new code. Each states why reuse is insufficient.

1. **K09 — task supervisor.** No owner. `tokio::spawn`/`JoinSet` are used directly in
   workers, so no structured ownership, cancellation propagation, panic isolation, or
   shutdown coordination. New: a host-layer `TaskSupervisor` (L2). It must **not** pretend
   to be a durable queue — durable jobs stay in the queue subsystem (K10 note).
2. **K05 — capability registry.** `ExtensionCapability`/`ProviderCapabilityProfile` are
   narrow. Nothing keeps the four levels distinct (compile feature / runtime availability /
   application permission / execution permission). New registry, or extend `infra/capability`.
3. **K06 — enforcement point.** The policy engine exists; nothing *forces* an operation to
   pass through it. New: one dispatch path (in the host layer) that calls
   identity→tenancy→capability→policy→admission before running the operation.
4. **K07 — configuration generations.** Validation exists; immutable generation id +
   atomic activate/rollback does not. Extend `keel-composition`.
5. **K12 — admission controller.** Budget types exist; the controller that reserves and
   releases on every path (incl. panic/timeout) does not. New, host layer.

Everything else is wiring or documentation over existing code.

---

## 4. Ownership rules (extends RF04 to the new layers)

| State | Authoritative owner | Never |
|---|---|---|
| Identity/tenant/error/deadline primitives | `crates/kernel` | tokio/axum/sqlx/provider code |
| Provider registry, topo-order, boot/shutdown | `keel-lifecycle` | application modules |
| Active execution context | `keel-context` | mutable global / thread-local |
| Policy decision | `platform-services/authorization` | kernel re-implementing policy |
| Admission, task supervision, pipeline dispatch | `keel-application-host` (L2) | `crates/kernel` |
| Config generations | `keel-composition` | a global mutable config |
| Runtime generation pinning (per-process) | host layer | kernel / adapters |
| Fleet rollout, cross-node generations | `crates/control` | inside the kernel (no consensus in kernel) |
| DB drivers, RLS, transactions | `adapters` | kernel or subsystem contracts |
| WASM sandbox internals | `keel-wasm` | extension authors |

Reinforced non-negotiables (from the source doc §21):

- Feature activation ≠ authorization. Compile feature and policy permission are separate checks.
- In-memory task ≠ durable job. The supervisor never claims crash safety.
- One authoritative owner per piece of state; no duplicate identity types outside `kernel`.
- Local generation atomicity ≠ cluster atomicity; the control plane owns cross-node rollout.

---

## 5. Roadmap mapped to reality

The source doc's K0–K11 increments, re-pointed at what exists:

| Step | Doc | Status here |
|---|---|---|
| K0 | Architecture & contracts | **This RFC** + RF04 + ADR-P0-03 |
| K1 | Bootstrap & lifecycle | Mostly EXISTS (builder + keel-lifecycle boot/shutdown); add feature-manifest validation |
| K2 | Execution context | EXISTS (keel-context); add deadline/cancellation/generation binding |
| K3 | Dependency & capability governance | Registry EXISTS; capability levels = gap (K05) |
| K4 | Policy enforcement | Engine EXISTS; **enforcement point = gap** (K06) |
| K5 | Resource & task governance | Budgets EXISTS; **admission + supervisor = gap** (K09/K12) |
| K6 | Config generations | Partial (K07) |
| K7 | Runtime generations | Host pinning new; fleet in `crates/control` |
| K8 | Signals & faults | Signals partial (K10); fault reaction partial (K11) |
| K9 | Subsystem integration | Subsystems exist; wire through the one dispatch path |
| K10 | Extension & sandbox | Manifests + WASM exist; trust gate = gap (K15) |
| K11 | Enterprise qualification | Separate qualification lane (tests exist per subsystem) |

---

## 6. Explicit non-goals

- No code, no new crates unless §3 proves reuse fails (it does not for K02/K04/K08).
- Not touching distribution/fuse (separate RFC), SBOM/provenance (separate lane).
- No distributed consensus, no DB/HTTP/WASM internals in the kernel.
- No folder tree created ahead of responsibility — each module appears when it has
  a contract, an owner, failure semantics and a test (source doc §11 warning).

---

## 7. Acceptance for this RFC

This RFC is "done" when: every K01–K16 has a cited owner; the five gaps are agreed as the
next work; the ownership table is enforced by at least one architecture test each
(extend RF04's KRN-* set). Implementation of each gap gets its own spec → plan → code cycle.
