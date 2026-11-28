# RF11 — Application Plan to Executable Request Path

**Status:** operation closure is integrated into the demo host boot; framework-wide route generation and handler identity binding remain open.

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
- Rust regression tests cover plan availability during provider init, duplicate-registration preservation, exact construction closure and final-plan mismatch detection. These tests are authored but cannot be compiled in the current environment.

## Missing integration edge

`Keel::prepare()` still does not automatically gather every app handler bundle and call `CommandBus::from_declared_operations()`, nor does the framework facade build a universal `PlanRoute` → HTTP router mapping. The demo has its own graph-driven HTTP router and now proves its handler closure before host plan publication, but that wiring is not yet a single reusable framework-owned router implementation. Handler identity is not yet pinned to module name/version, execution profile, policy revision and generation as a single signed executable closure.

## Required implementation

1. Move the demo's final-plan/handler closure check into reusable framework composition; use the exact attached `ApplicationPlan.services` table.
2. Bind handler identity to module name, module version, execution profile, policy revision and generation.
3. Refuse plan publication when any route references a missing operation or operation references an unavailable handler; the current demo check proves the service table but not every route's runtime dispatch binding.
4. Ensure middleware/auth/tenant resolution occurs before handler invocation and route-level capability checks are not bypassed by alternate transports.
5. Define error mapping and request/response schema compatibility at the transport boundary.
6. Add end-to-end tests that start from a discovered module manifest and exercise HTTP dispatch through the pinned bus and generation.

## Acceptance

For each route: exactly one module/operation binding, exactly one selected handler, deterministic parameter extraction, verified context, policy check, idempotency/transaction boundary where required, and observable correlated result. Negative tests must prove no unknown operation, handler shadowing or direct dispatch bypass can execute.
