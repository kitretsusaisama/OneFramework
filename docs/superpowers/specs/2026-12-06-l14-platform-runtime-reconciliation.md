# L14 Platform Runtime — Reconciliation RFC

Status: PROPOSED (design) · Date: 2026-12-06 · Scope: **architecture reconciliation only — no code**

This RFC reconciles the proposed "L14 Platform Runtime" (11 subsystems: bootstrap,
lifecycle, supervisor, scheduler, executor, resource manager, dependency graph, health,
upgrade, recovery, diagnostics) against what **already exists** in this workspace.

It binds to, and does not supersede:

- `docs/architecture/constitution/v1/02-CAPABILITY-OWNERSHIP.csv` — the **6-system** model
  and 16 canonical capabilities (System 1 Kernel, 2 Application Composition, 3 Runtime Data
  Plane, 4 Control Plane, 5 Adapters, 6 Framework/Dev).
- `docs/architecture/constitution/v2/package-ownership.csv` — per-package ownership rows.
- The **K06 Master RFC** (`2026-12-06-kelson-kernel-master-rfc.md`) — kernel boundary.
- RF04 / ADR-P0-03 — `crates/kernel` stays infrastructure-free.

The single rule: **map every L14 subsystem to a real owner before proposing any
implementation.** "Missing" is only claimed when the table shows nothing owns it.

---

## 1. The headline: L14 is not greenfield

The proposed runtime is ~70% already built — spread across **three** crates that the repo's
constitution already names as distinct systems:

| Proposed L14 subsystem | Existing owner | Evidence |
|---|---|---|
| Bootstrap | `crates/application` (`app.rs` builder), `keel-lifecycle::boot` | builder, `boot()` |
| Lifecycle + state machine | `crates/application/lifecycle/{engine,state_machine,stage}` + `kernel/lifecycle` | state machines exist |
| Dependency graph | `crates/application/composition/dependency_resolver.rs`; `keel-lifecycle` Kahn topo-sort | cycle = boot refusal |
| Executor / dispatch | `crates/runtime/engine/{executor,dispatcher}.rs` | `ExecutionEngine` |
| Scheduler | `crates/runtime/job/job_scheduler.rs`; `runtime/request/rate_limiter.rs` | both exist |
| Resource manager | `crates/kernel/limits/budget`; `runtime/wasm/resource_limits`; K06 admission | layered |
| Upgrade / generations | `crates/runtime/generation/*` (9 files: activation_set, lease, registry, lifecycle, pinning, resource_graph) | full generation machinery |
| Recovery / checkpoints | `crates/runtime/agent/checkpoint.rs`; `crates/control/activation/durable_recovery.rs` | journal + checkpoints |
| Restart budgets / breaker | `platform/keel-adapter-kit/resilience.rs` (`RetryBudget`, `CircuitBreaker`, `RetryPolicy`) | primitives exist |
| Health / readiness | per-adapter `ReadinessReport`; `crates/application::is_ready()` (probe-based) | KAF-001 test: probe failure blocks readiness |
| Diagnostics | `keel-lifecycle`, telemetry crates | existing |

**Net: 9 of 11 subsystems have a clear owner today.** Two are genuinely thin (below).

---

## 2. The architectural correction the doc itself half-makes

The L14 document is written as one monolithic "Platform Runtime." The repository already
refuses that — its constitution defines **six systems with independent contracts**, which is
exactly the doc's §20 "stronger version" (four cooperating systems):

| Constitution system | Crate(s) | What it owns |
|---|---|---|
| **System 1 — Kernel** | `crates/kernel` | trusted primitives, enforcement (no async/infra) |
| **System 2 — Application Composition** | `crates/application`, `keel-composition`, `keel-configuration` | manifests, IoC, plans, dependency resolution |
| **System 3 — Runtime Data Plane** | `crates/runtime`, `keel-app-host`, `keel-lifecycle` | boot, execute, route, lease, generations |
| **System 4 — Control Plane** | `crates/control` | activation, fleet, rollout, reconcile |
| **System 5 — Adapters** | `crates/adapters`, `keel-adapter-kit` | DB/Redis/etc + resilience primitives |
| **System 6 — Framework/Dev** | `framework/keel`, tooling | public surface, CLI |

**Recommendation: do NOT collapse these into one L14 monolith.** Keep the 6-system split;
treat "L14 Platform Runtime" as **Systems 2+3 working together**, not a new layer. A single
mega-runtime would re-create the "second kernel" weakness the doc warns against (§20).

The one real risk in the current split: `crates/runtime` (System 3) and `crates/application`
(System 2) both contain lifecycle/execution machinery. The constitution marks both
`REVIEW_REQUIRED` / `NOT_APPROVED`. The RFC below resolves *which* owns what.

---

## 3. The two genuine gaps

### Gap A — Supervisor (process/task supervision loop)

`RetryBudget`, `CircuitBreaker`, `RetryPolicy` exist as **primitives** in
`keel-adapter-kit/resilience.rs`, but **no component runs a supervising loop** that owns a
task set, applies restart policy, isolates panics, and coordinates with shutdown. `JoinSet`
appears ad-hoc in `platform-services/events/worker.rs`. This is the real absence.

**Owner:** System 3 (`crates/runtime`), because it owns execution/lifecycle. New
`runtime/supervisor/` composing the existing resilience primitives (do not reimplement them).

**IMPLEMENTED (2026-12-06)** — `crates/runtime/src/supervisor/mod.rs`:

- `TaskSupervisor` owns a task set; `run_until_idle` runs each once and isolates a panic
  (inner `tokio::spawn` + `JoinError::is_panic`) into `SupervisorReport.panicked` — a panic
  never restarts and never crashes the supervisor.
- `spawn_fallible`/`run_fallible` restart a transient failure up to `max_restarts`, each
  attempt gated by a per-task `CircuitBreaker` (`keel-adapter-kit`), then mark `exhausted`.
- `shutdown()`/`shutdown_handle()` (`tokio::sync::Notify`) end a long run promptly.
- Dependency edge `runtime → keel-adapter-kit` added to `deps-policy.toml` (ADR
  `ADR-supervisor-dep-runtime-adapter-kit`); `cargo xtask dep-rules` clean.
- Panic payload is swallowed (reported as `panicked`), consistent with the earlier path.
  Durable restart across process death is the queue's job, not the supervisor's.

### Gap B — Unified health aggregator

Every adapter reports `ReadinessReport`; `crates/application::is_ready()` exists; the host
exposes `/readyz`. But **no single aggregator composes** per-dependency readiness into one
runtime readiness state (READY/DEGRADED/DRAINING/...) with explicit dependency semantics.

**Owner:** System 3 host layer (`keel-application-host`), aggregating the existing
`ReadinessReport`s. Reuse `keel-adapter-kit::HealthStatus`/`ReadinessReport`; don't invent
new status enums.

**IMPLEMENTED (2026-12-06)** — `/readyz` re-probes live readiness instead of reporting
boot-time state:

- `LifecycleBoot::reprobe_readiness()` + a cloneable `ReadinessProbeHandle` (`reprobe()`)
  re-run each provider's existing `Provider::ready()` and aggregate: a required-unready
  provider makes the runtime unready; an optional-unready provider is `degraded`.
- `HostShared` carries the `ReadinessProbeHandle`; `Host`/`DerefMut`/`shutdown` are
  unchanged (an `Arc<LifecycleHost>` was impossible — `shutdown()` needs `&mut`).
- `/readyz` returns `ready`, `booted`, `degraded`, `unready`, `providers`.
- **Known limitation (snapshot semantics):** the host captures the probe handle at boot;
  a module registered AFTER boot is not re-probed by an already-built router's `/readyz`
  until the handle is refreshed. The `booted` flag still forces 503 after `shutdown()`.

Everything else in the L14 list exists; the work there is **wiring and documentation**, not
new subsystems.

---

## 4. Ownership rules (extends the constitution)

| Concern | Authoritative owner | Never |
|---|---|---|
| Kernel enforcement primitives | System 1 `crates/kernel` | runtime/adapters |
| Boot, lifecycle state machine | System 3 `keel-lifecycle` + `application/lifecycle` | kernel |
| Module/service composition, IoC | System 2 `crates/application`, `keel-composition` | runtime |
| Execution engine, routing, leases | System 3 `crates/runtime` | application |
| Generation activation (local) | System 3 `runtime/generation` | control plane |
| Fleet rollout, cross-node | System 4 `crates/control` | inside runtime |
| Resilience primitives | System 5 `keel-adapter-kit::resilience` | re-implemented per caller |
| **Task supervision loop** | System 3 (new) | kernel / adapters |
| **Health aggregation** | System 3 host layer (new) | per-adapter ad hoc |
| Readiness of a dependency | the adapter that owns it | aggregated only from real probes |

Reinforced (from the doc, kept): a service being *alive* ≠ *ready*; runtime readiness must be
a **computed** state, not a boolean set after init; the control plane must never be on the
request hot path; restart policy must never bypass kernel resource limits.

---

## 5. Roadmap mapped to reality

The doc's Phase A–H, re-pointed:

| Doc phase | Actual work here |
|---|---|
| A — architecture/contract freeze | **This RFC** + approve the constitution's `REVIEW_REQUIRED` rows |
| B — runtime foundation | Mostly EXISTS (boot, lifecycle, dep graph); add **health aggregator** (Gap B) |
| C — execution & resource governance | EXISTS (executor, admission, K06, K12 hooks); wire backpressure |
| D — supervision & recovery | **Gap A**: supervisor over existing resilience primitives |
| E — generations & upgrades | EXISTS (`runtime/generation/*`); verify rollback path |
| F — platform services | Across `platform/*`; per-service contract review |
| G — distributed platform | `crates/control` EXISTS (fleet, cutover, rollback); no new kernel consensus |
| H — app & developer ecosystem | `framework/keel` + tooling EXIST |

---

## 6. Explicit non-goals

- No new monolithic "L14" crate; the 6-system split stands.
- No code in this RFC; each gap gets its own spec → plan → TDD cycle.
- No distributed consensus in any runtime crate (System 4 owns cross-node).
- No restructuring the repo into the doc's §12 folder tree — that's a target sketch, and the
  doc itself says do not move blindly.

---

## 7. Acceptance for this RFC

Done when every L14 subsystem has a cited owner; the 6-system split is reaffirmed; the two
gaps (supervisor, health aggregator) are agreed as the next work; and the constitution's
`REVIEW_REQUIRED` runtime rows are either approved or explicitly deferred. Implementation of
each gap gets its own spec → plan.
