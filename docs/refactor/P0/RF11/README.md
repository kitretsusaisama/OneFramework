# RF11 — Application Plan to Executable Request Path

**Status:** PARTIAL — operation closure is framework-owned at `Keel::prepare()`; the discovered-manifest → HTTP dispatch path is now executed end-to-end (item 6 done). Handler-identity binding, per-route dispatch binding and ingress middleware order remain open.

## Existing source chain

- Manifest discovery and graph validation: `platform/keel-registry/src/discovery.rs`, registry graph compiler.
- Canonical plan: `platform/keel-registry/src/application_plan.rs`.
- Plan contains sorted module entries, resolved route entries and declared service/operation entries, including route-less operations.
- Facade: `framework/keel/src/builder.rs` discovers manifests, compiles `PlatformGraph`, constructs `ApplicationPlan`, and attaches it to `ApplicationHost` before boot.
- Serving: `crates/runtime/src/serving/mod.rs` resolves a route, checks capability and invokes a registered `ServingHandler`.

## Integration applied

- When an `ApplicationPlan` is attached to `ApplicationHost::builder()` before boot, the host injects a typed `Arc<ApplicationPlan>` bootstrap service into the lifecycle registry before any provider `init` runs. Providers can therefore bind to the exact plan that the host exposes through `/_host/plan`; late bootstrap insertion is refused.
- `CommandBus::from_declared_operations()` accepts the canonical qualified operation strings from `ApplicationPlan.services` without introducing an upward dependency from the execution crate to `keel-registry`. It rejects malformed or duplicate declarations, extra handlers, duplicate handler registrations and every missing handler before returning a bus.
- `CommandBus::register()` now checks for duplicates before mutating the handler map. Previously a duplicate attempt returned an error after replacing the original handler.
- `CommandBus::validate_declared_operations()` validates an already assembled command bus against the final operation list, including missing and undeclared operations. `from_declared_operations()` uses the same exact-closure check.
- The production-shaped `keel-host-demo` boot now compiles the graph after module providers have registered validation extensions, constructs the canonical ApplicationPlan, validates every declared operation against the live CommandBus, and only then attaches/publishes the host plan. A missing or stale handler now refuses startup before ingress.
- Rust regression tests cover plan availability during provider init, duplicate-registration preservation, exact construction closure and final-plan mismatch detection.

## Framework-owned closure (RF11 item 1)

`framework/keel/src/builder.rs::prepare()` now performs the closure check itself, so every application that boots through the published facade is covered rather than only the demo:

- `ApplicationPlan::from_graph()` yields the declared operation table; its `services[*].qualified` strings are collected before the host boots.
- After `boot()`, the facade reads the typed `CommandBus` out of the lifecycle registry and calls `validate_declared_operations()` on exactly that table. A missing, extra or stale handler refuses preparation with `application plan/handler closure rejected: …`.
- A plan that declares operations while **no** `CommandBus` is registered also refuses — an unavailable bus is a different failure from unused handlers, and silently proceeding would ship a plan that cannot dispatch.
- An application that declares no operations and registers no bus still prepares; most facade tests legitimately boot no command bus.
- Route→operation existence is not re-checked here: `GRAPH-ROUTE-OP` / `GRAPH-RESOURCE-OP` / `GRAPH-ROUTEFILE-OP` in `platform/keel-registry/src/lib.rs` already reject a route naming an undeclared operation at graph compile time. Re-deriving it in the facade would duplicate a proven gate.

`framework/keel` gains `keel-command` as a workspace port (`deps-policy.toml` `[allow."keel"].platform`), re-exported as `keel::keel_command` and registered as `FACADE-API-0036`. The external dependency budget (D-62) is untouched.

## Missing integration edge

`Keel::prepare()` closes the **service table** against the booted handler table, but still does not build a universal `PlanRoute` → HTTP router mapping. The demo keeps its own graph-driven router. Handler identity is not yet pinned to module name/version, execution profile, policy revision and generation as a single signed executable closure. `PlanService` carries `{qualified, module, profile}` only, so view-model-versus-domain drift within a single `module.operation` pair remains invisible to the closure check.

## Required implementation

1. ~~Move the demo's final-plan/handler closure check into reusable framework composition; use the exact attached `ApplicationPlan.services` table.~~ **Done** — `Keel::prepare()` (above).
2. Bind handler identity to module name, module version, execution profile, policy revision and generation. **Open**
3. Refuse plan publication when any route references a missing operation or operation references an unavailable handler. **Partly done** — the service table is closed at `prepare()`; route→operation is proven at graph compile (`GRAPH-ROUTE-OP`), but per-route dispatch binding is not yet asserted. **Open**
4. Ensure middleware/auth/tenant resolution occurs before handler invocation and route-level capability checks are not bypassed by alternate transports. **Open**
5. Define error mapping and request/response schema compatibility at the transport boundary. **Open**
6. Add end-to-end tests that start from a discovered module manifest and exercise HTTP dispatch through the pinned bus and generation. **Done** — see *Executed 2026-12-03* below.

## Executed 2026-12-03

`cargo test -p runtime --test rf11_manifest_to_http_dispatch --features http` → **3 passed**.
Every hop is the production hop, with no test-only shortcut except `AllowAll`
authorization (the engine's `PlanCompiler` always requires an authorization
port, and authz semantics are RF15's blocker, not this row's):

- `a_discovered_manifest_serves_http_through_the_pinned_bus` — writes a real
  `modules/things/module.toml`, runs `discover_manifests` → `PlatformGraph::compile`
  → `ApplicationPlan::from_graph` → `CommandBus::from_declared_operations` →
  `RadixRouter` keyed on `route.qualified` → `ServingPlane` generation 1, then
  makes a **real TCP `GET`** via `runtime::serving::http::spawn`. Asserts HTTP
  200, `x-kelson-generation: 1`, and a body naming `things.index` that only the
  registered handler could produce. It also asserts the route-less declared
  operation `things.health` is still on the bus, so the check is over the
  service table, not just the routes.
- `a_published_route_with_no_handler_cannot_execute` — a route published with a
  handler id that was never registered fails closed at the serving boundary:
  **404** with public code `ERR_NOT_FOUND`, no handler runs.
- `an_undeclared_operation_is_refused_by_the_bus` — `things.ghost`, dispatched
  with a genuinely valid signed context, is refused and the error names it; the
  bus cannot invent a handler for an operation the plan never declared.

The test lives in `crates/runtime` because the HTTP stack (axum/reqwest/rustls)
is that crate's own `http` feature. Declaring the same edges on
`crates/application` pulled the whole stack into the workspace check graph and
pushed `target/` from 950 MB to 1.18 GB, failing WP-CACHE; the gate is back to
**950.2 MB / 1.00 GB** after the move.

Still **open** for this row: handler identity pinned to module name/version,
profile, policy revision and generation (item 2); per-route dispatch binding
asserted for *every* route rather than the one fixture (item 3); and ingress
middleware/auth/tenant order proven before handler invocation (item 4). The
three tests above prove the path executes and that two bypasses fail closed —
they do not prove the acceptance sentence for an arbitrary plan.

## Acceptance

For each route: exactly one module/operation binding, exactly one selected handler, deterministic parameter extraction, verified context, policy check, idempotency/transaction boundary where required, and observable correlated result. Negative tests must prove no unknown operation, handler shadowing or direct dispatch bypass can execute.
