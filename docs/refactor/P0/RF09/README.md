# RF09 — Kernel and Foundation Contract Convergence

**Status:** boundary map prepared; no package/type consolidation approved.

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
