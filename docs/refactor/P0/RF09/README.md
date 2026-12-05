# RF09 — Kernel and Foundation Contract Convergence

**Status:** host adapter mapping ratified and implemented (RF09 item 3); four
of the five "work required" items are executable and green or answered with
evidence — the serialized state contract, the monotonic-is-not-persistable
invariant, (item 5) the persisted-deadline golden wire vector plus the
no-laundering compile-time guard and the `ModuleState`↔`LifecycleState` adapter
with its model tests, (item 2) the wire-consumer inventory, which shows
`ModuleState` is the one lifecycle enum that crosses the wire and the three
kernel enums derive serde with no consumer, and (RF09-002) the persisted
wall-clock deadline's cross-host comparability, established by source audit of
both SQL adapters (live-server lane still owed). Item 1 (the full call-site map)
and the `ApplicationState`/`AppState` axis reconciliation remain open.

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

## Executed 2026-12-04 — item 5 (partial: the two deadline axes)

- `cargo test -p keel-core --lib` → **94 passed** (4 new, in `locale.rs::tests`).
  Golden vectors for the **persisted wall-clock** `keel_core::Deadline`:
  - `the_persisted_deadline_is_the_iso8601_form_time_emits` pins the exact wire
    string `{"at":"+002026-01-02T03:04:05.000000000Z"}`. The persisted form is a
    protocol: swapping the `#[serde(with = "time::serde::iso8601")]` attribute,
    or a `time` update that changes that format, now fails a test instead of
    silently changing every stored deadline. (Note it is *not* plain RFC3339 —
    the six-digit signed year and nanosecond precision are `time`'s iso8601.)
  - round-trip without instant loss; inclusive expiry on the same clock;
    `from_timeout` measured from a supplied `now`.
- `cargo test -p runtime --features http --doc` → **2 passed**. The
  no-laundering guard on `ServingContext`:
  1. a **positive control** doctest that *executes* — it builds both
     `kernel::Deadline` (monotonic) and `keel_foundation::Deadline` (persisted)
     through their real constructors, proving both crates resolve in the
     doctest context and neither constructor is mistyped;
  2. a `compile_fail` twin identical except it adds `.into()`, which fails with
     `E0277: the trait bound keel_foundation::Deadline: From<kernel::Deadline>
     is not satisfied`.

  **Non-vacuity was verified mechanically, not assumed:** temporarily removing
  the `compile_fail` marker made the twin hard-fail with exactly that `E0277`,
  while the positive control still compiled. So the `compile_fail` can only be
  failing for the absent conversion — not for a path that failed to resolve.
  (Pinned error codes like `compile_fail,E0277` are **not** enforced on this
  toolchain — a bogus `compile_fail,E9999` still passes — so the positive
  control, not the code annotation, is what carries the proof here.)

## Executed 2026-12-04 — item 3 (the host adapter mapping) and item 5 (state-machine model tests)

- `cargo test -p application --lib lifecycle::module_state` → **8 passed**.
  `crates/application/src/lifecycle/module_state.rs` is the ratified adapter
  between `keel_lifecycle::ModuleState` (9 states, the provider/module machine
  `/readyz` reads) and `kernel::lifecycle::state::LifecycleState` (11 states,
  the canonical component machine). Both types are foreign to `application`, so
  the orphan rule forbids `impl From`/`TryFrom`; the adapter is two free
  functions, `to_kernel` (total) and `to_module` (partial).

  The mapping is versioned (`MAPPING_VERSION`) and **not** transition-preserving.
  The two asymmetries are encoded, not papered over:
  - `ModuleState` has **no drain phases**, so `Draining`/`Stopping` have no
    source and the reverse direction returns `NoModuleState` instead of
    inventing a serving state for a draining module.
  - `ModuleState::Failed` **may still transition to `Stopped`** (a failed startup
    can finish teardown) while `LifecycleState::Failed` is terminal. Both map to
    the same observed label; the module machine remains the authority for
    teardown, and the tests pin exactly that.

  The tests assert model properties, not conversions: `Ready→Active` with every
  other pair the identity, injectivity of the forward table, serving posture
  preserved (`is_serving()` agrees across the boundary for all 9 states),
  drain-tail refusal, round-trip for the other 9 kernel states, the Failed
  terminality flip, and that the mapping wears its version.

## Executed 2026-12-04 — item 2 (the persisted/wire consumer inventory)

Item 2 asks which enums actually cross a boundary, because an enum that is never
serialized needs no golden vector and one that is needs a versioned migration.
The answer, from a full-tree grep rather than assumption:

| enum | crate | serde | wire consumers |
|---|---|---|---|
| `ModuleState` | `keel-lifecycle` | yes | **yes** — `/modules` in `keel-host-demo`; pinned by `module_state_wire_contract` |
| `AppState` | `kernel::lifecycle` | derives `Serialize`/`Deserialize` | **none** — every reference is an in-process state machine read (`engine.rs`, `transition.rs`, `ownership.rs`); no `serde_json` call, no response struct field, no numeric-discriminant cast |
| `LifecycleState` | `kernel::lifecycle` | derives `Serialize`/`Deserialize` | **none** — held in `LifecycleEngine`'s `BTreeMap`; never serialized |
| `ExtensionLifecycleState` | `kernel::extension` | derives `Serialize`/`Deserialize` | **none** — exercised only by in-process tests |

So the single lifecycle enum on the wire already carries the golden pin it
needs, and the other three are `Serialize` derivations with no consumer. That is
why `AppState` has no wire vector: one would pin a contract nothing reads, and
the trait is a public-surface liability rather than a persistence guarantee
(`kernel` is not a published crate; the facade re-exports `keel-lifecycle`, not
`kernel::lifecycle`). `crates/control`'s `ExtensionTransition` *contains*
`ExtensionLifecycleState` behind serde, but has no producer or consumer in the
tree — the same conclusion.

Still open: the full call-site map (this adapter makes it possible but does not
enumerate callers) and the `ApplicationState`/`AppState` axes — four lifecycle
enums exist and RF09 does not merge them.

## Executed 2026-12-05 — RF09-002 (the persisted wall-clock deadline across hosts)

Row RF09-002 asks that a wall-clock expiry persisted in a database "remains
comparable across hosts". Its stated verification method is "DB adapter
integration tests", which needs a live server — but the property itself can be
read off the shipped SQL, and it holds on both backends.

**Deadlines are stored as an absolute instant, not a local time.**

- PostgreSQL: `database/migrations/20261121000009_kf06_timer_deadline_control.sql`
  types the column `deadline_at timestamptz` — an absolute instant with an
  explicit zone, so two hosts reading it agree regardless of their `TimeZone`
  setting.
- MySQL: `database/migrations-mysql/20261121000009_...sql` types it
  `DATETIME(6)` — zone-naive. That is safe here only because every value written
  and every comparison is derived from the epoch, never from `NOW()`'s local
  rendering: the adapter stores `deadline_at_epoch_ms` (`workflow_storage.rs:447`)
  and its read path uses `TIMESTAMPDIFF(...,'1970-01-01 00:00:00',UTC_TIMESTAMP(6))`
  (line 125). The code says so itself at lines 465-467: *"DATETIME columns
  in this adapter carry UTC wall-clock values. FROM_UNIXTIME() depends on the
  MySQL session time zone, so derive the value from the epoch with DATE_ADD
  against a UTC literal instead."* All 62 `UTC_TIMESTAMP(6)` references in that
  file are UTC; there is no `NOW()` / `NOW(3)` call anywhere in it.

**Expiry is judged by the database's clock, not a host's.**

Every deadline comparison is server-side — `deadline_at<=clock_timestamp()`
(PostgreSQL, `workflow_storage.rs:2525` and again at 2566/2635; the lease check
at line 1010 is the same shape) and `deadline_at>UTC_TIMESTAMP(6)` (MySQL, e.g.
line 84). No host computes "is this due" from its own wall clock, so a host with
a skewed clock cannot expire or extend another host's persisted deadline.

**This is deliberately not the monotonic axis.** `kernel::Deadline` is the
process budget and the README's existing `compile_fail` doctests prove it is not
`serde::Serialize`; the persisted deadline is `keel_core::locale::Deadline` (an
`OffsetDateTime` with the pinned iso8601 golden vector above, exposed on the
facade as `keel_foundation::Deadline` — `Cargo.toml:176` aliases the package).
The two are never converted into each other — the same no-laundering guard pins
that on `ServingContext`. So RF09-002 is the *correct* use of wall-clock time at
a storage boundary, which the acceptance clause ("no monotonic tick is persisted
or sent across hosts") also requires.

What stays open, honestly: no test executes this against a live PostgreSQL or
MySQL, so the SQL is verified by reading, not by running. Matrix row RF09-002
advances from an unexamined `OPEN_DATABASE` to **PASS_STATIC** on that basis —
the property is established in source, the live-server lane is still owed.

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
