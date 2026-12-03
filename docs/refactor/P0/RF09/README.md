# RF09 — Kernel and Foundation Contract Convergence

**Status:** boundary map prepared; no package/type consolidation approved. Two
of the five "work required" items are now executable and green — the serialized
state contract and the monotonic-is-not-persistable invariant.

## Executed 2026-12-03

- `cargo test -p keel-lifecycle --test module_state_wire_contract` → **3 passed**.
  Pins the one lifecycle enum with a hand-written serde implementation:
  each variant keeps its persisted **name**, its legacy **numeric ordinal**,
  and an unknown name/ordinal is refused rather than defaulted. `ModuleState`
  crosses the wire today (`/modules` management response in `keel-host-demo`),
  and until now a rename or renumber would have passed every existing test.
- `cargo test -p kernel --doc` → **2 passed**. Two `compile_fail` doctests
  assert `kernel::deadline::Deadline` and `kernel::clock::MonotonicInstant` are
  **not** `serde::Serialize`: a monotonic tick has no cross-process epoch, so
  persisting one would write a number that decodes to nonsense.
- `cargo test -p kernel --test kaf001_lifecycle_contracts` → **23 passed**
  (the pre-existing machine model tests: forward path, terminal reachability,
  cancellation-before-readiness).

Still open: the call-site map, the persisted/wire consumer inventory for
`AppState`, the ratified host adapter mapping between `ModuleState` and
`LifecycleState` (12 vs 22 call sites, no adapter exists), and the
wall-clock-vs-monotonic collision at every boundary that carries both.

## Actual overlap found

| Concern | Existing representation | Risk / required decision |
|---|---|---|
| Application lifecycle | `crates/kernel/src/lifecycle/state.rs::AppState` | Application instance has Created → Configured → Composed → Initializing → Ready → Draining → Stopping → Stopped/Failed/Cancelled |
| Component lifecycle | `crates/kernel/src/lifecycle/state.rs::LifecycleState` | Includes Active, Degraded, Draining, Stopping, Stopped, Disabled and Failed |
| Provider/module lifecycle | `platform/keel-lifecycle/src/lib.rs::ModuleState` | Includes Discovered, Validated, Registered, Initialized, Ready, Degraded, Disabled, Stopped and Failed; no component drain phases |
| Application host lifecycle | `crates/application/src/lifecycle/engine.rs` | Separate resource ownership, readiness, drain and teardown orchestration remains |
| Monotonic deadline | `crates/kernel/src/deadline.rs::Deadline` | Correct for request execution budgets and timeout enforcement |
| Wall-clock deadline | `platform/keel-core/src/locale.rs::Deadline` | Absolute `OffsetDateTime`; used for persisted/business expiry semantics, not interchangeable with monotonic time |
| Clock contracts | `crates/kernel/src/clock/monotonic.rs`, `platform/keel-core/src/clock.rs`, foundation clock reexports | Must define which clock controls process deadlines, persisted expiry, business calendar and distributed lease estimates |

## Decision rule

Do not alias the two deadline types. Do not force an application-instance state into a component-state enum. The convergence target is one authoritative contract per semantic axis, with explicit adapters at boundaries. Legacy serialized values need versioned migration and compatibility tests before enum values or names change.

## Work required

1. Build a call-site map for every enum, state transition and deadline constructor.
2. Identify persisted/wire serialization consumers and numeric discriminants.
3. Ratify the kernel lifecycle contract and explicit host adapter mapping.
4. Replace duplicate clock/deadline abstractions only where semantic equivalence is proven.
5. Add compile-time/API-surface tests plus serialization golden vectors and state-machine model tests.

## Acceptance

No state has two independent authorities; no wall-clock instant is used as a monotonic budget; no monotonic tick is persisted or sent across hosts; all serialized state migrations remain backward-compatible or explicitly versioned; drain and cancellation semantics are tested under timeout and provider failure.
