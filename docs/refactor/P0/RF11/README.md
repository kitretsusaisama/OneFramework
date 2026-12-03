# RF11 — Application Plan to Executable Request Path

**Status:** PARTIAL — operation closure is framework-owned at `Keel::prepare()`; the discovered-manifest → HTTP dispatch path is now executed end-to-end (item 6 done); every route is now bound to exactly one service entry with an agreeing profile at plan construction (item 3 done); auth and the pinned capability are proven to precede handler invocation and the handler table is unreachable around them (item 4, ordering only). The declared-versus-compiled *execution profile* is bound at the closure check (item 2, partial); module version, policy revision and generation have no carrier on either the plan or the plan the handler compiles, and remain open. Compiling the plan's middleware `chain` into the generation's policy set, and wire error/schema compatibility (item 5), remain open.

## Existing source chain

- Manifest discovery and graph validation: `platform/keel-registry/src/discovery.rs`, registry graph compiler.
- Canonical plan: `platform/keel-registry/src/application_plan.rs`.
- Plan contains sorted module entries, resolved route entries and declared service/operation entries, including route-less operations.
- Facade: `framework/keel/src/builder.rs` discovers manifests, compiles `PlatformGraph`, constructs `ApplicationPlan`, and attaches it to `ApplicationHost` before boot.
- Serving: `crates/runtime/src/serving/mod.rs` resolves a route, checks capability and invokes a registered `ServingHandler`.

## Integration applied

- When an `ApplicationPlan` is attached to `ApplicationHost::builder()` before boot, the host injects a typed `Arc<ApplicationPlan>` bootstrap service into the lifecycle registry before any provider `init` runs. Providers can therefore bind to the exact plan that the host exposes through `/_host/plan`; late bootstrap insertion is refused.
- `CommandBus::from_declared_operations()` accepts the canonical service declarations from `ApplicationPlan.services` — `{qualified, profile}` — without introducing an upward dependency from the execution crate to `keel-registry`. It rejects malformed or duplicate declarations, extra handlers, duplicate handler registrations, every missing handler, and a handler whose compiled profile differs from the declared one, all before returning a bus.
- `CommandBus::register()` now checks for duplicates before mutating the handler map. Previously a duplicate attempt returned an error after replacing the original handler.
- `CommandBus::validate_declared_operations()` validates an already assembled command bus against the final service table, including missing and undeclared operations and a handler whose compiled profile differs from the declared one. `from_declared_operations()` uses the same exact-closure check.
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

`Keel::prepare()` closes the **service table** against the booted handler table, but still does not build a universal `PlanRoute` → HTTP router mapping. The demo keeps its own graph-driven router. Of the identity tuple in item 2, only the execution profile is now bound (below); module version, policy revision and generation are not bound because neither `PlanService {qualified, module, profile}` nor `ExecutionPlan` carries them, and no `PolicyRevision` type exists in the workspace (`keel-core/src/revision.rs` has `PlatformRevision`, `AuthorizationRevision`, `FeatureRevision` only). Adding those fields would move the canonical plan hash (`write_pin`/`read_pin`/`matches_graph`) and change `ExecutionPlan`'s wire shape, so they are deferred rather than invented here.

## Required implementation

1. ~~Move the demo's final-plan/handler closure check into reusable framework composition; use the exact attached `ApplicationPlan.services` table.~~ **Done** — `Keel::prepare()` (above).
2. Bind handler identity to module name, module version, execution profile, policy revision and generation. **Partly done** — profile is bound (below). Module name is the operation-id prefix, so it cannot drift. Module version, policy revision and generation have no carrier on either side and no `PolicyRevision` type exists; **open** for those three.
3. Refuse plan publication when any route references a missing operation or operation references an unavailable handler. **Done** — the service table is closed at `prepare()`; route→operation existence is proven at graph compile (`GRAPH-ROUTE-OP` / `GRAPH-ROUTEFILE-OP`), and `ApplicationPlan::from_graph` now asserts the binding for **every** route: `PLAN-ROUTE-SERVICE` if a route resolves an operation the service table does not carry, and `PLAN-ROUTE-PROFILE` if the route's profile disagrees with the service entry's. Fixing that exposed a real mismatch: `resolve_route_plans` read the profile from the route's *own* module, so a root route-file route (synthetic module, no capabilities) silently got `Command` while the service table held the declaring module's profile; it now resolves through `graph.operations` like the demo already did.
4. Ensure middleware/auth/tenant resolution occurs before handler invocation and route-level capability checks are not bypassed by alternate transports. **Done for ordering, not for ingress middleware.** Auth (anonymous → `Authentication`) and the pinned policy capability (missing → `Authorization`) are decided in `ServingPlane::handle` *before* handler selection, and the handler table is a private `HandlerTable` invoked only there, so no transport can reach a handler around them — shown by `serving::ingress_ordering_tests`. The plan's `chain` (`auth`/`verified`/`signed`/`throttle`) is still not bridged into `ResolvedBehaviour.policies` by any production builder, and the facade and demo construct no `ServingPlane` at all, so this row's ordering guarantee is proven at the engine boundary rather than wired into a deployed host. **Open** for middleware/policy compilation.
5. Define error mapping and request/response schema compatibility at the transport boundary. **Open**
6. Add end-to-end tests that start from a discovered module manifest and exercise HTTP dispatch through the pinned bus and generation. **Done** — see *Executed 2026-12-03* below.

## Profile binding (RF11 item 2, partial)

`CommandBus` gained a public `DeclaredService { qualified: String, profile: ExecutionProfileKind }`. `from_declared_operations` and `validate_declared_operations` now take `&[DeclaredService]` instead of `&[String]`, so the declaration carries the semantics the plan promised. After the exact operation-set check passes, `validate_declared_operations` compares `handler.plan().profile.kind` against the declared profile for every operation and refuses with:

```
command handler profile differs from ApplicationPlan; drifted=[<op> (declared <X>, handler compiled <Y>), ...]
```

A handler that compiled `Command` semantics for a service the plan declared `READ` would otherwise dispatch under the wrong profile invisibly — that is precisely the view-model-versus-domain drift this row names. The check lives in the one function all three boot paths route through, so the facade (`keel/src/builder.rs`), the demo (`examples/keel-host-demo/src/lib.rs`) and the runtime end-to-end test inherit it. `PlanService` and `ApplicationPlan` are untouched, so the canonical plan hash does not move, and no `Cargo.toml` changed: `ExecutionProfileKind` arrives through the already-declared `keel-foundation` port.

Two tests pin it: `keel-command`'s `declared_operation_set_rejects_a_handler_that_compiled_other_semantics` and the facade's `facade_builder_refuses_a_handler_that_compiled_other_semantics`. Executed: `cargo test -p keel-command --lib` → 11 passed; `cargo test -p keel --lib` → 11 passed; `cargo test -p runtime --test rf11_manifest_to_http_dispatch --features http` → 3 passed.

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

Still **open** for this row: the rest of item 2 — module version, policy revision and generation are unbound because no plan or handler carries them; and ingress middleware/auth/tenant order proven before handler invocation (item 4). The execution profile *is* bound (see *Profile binding*), every route's service binding *is* asserted at plan construction (see *Route binding*), and the three tests above prove the path executes and that two bypasses fail closed — they do not prove the acceptance sentence for an arbitrary plan.

## Route binding (RF11 item 3)

`ApplicationPlan::from_graph` now walks every route after the service table is sorted and refuses the plan on two conditions, returning them as `GraphViolation`s alongside the graph's own codes:

- `PLAN-ROUTE-SERVICE` — the route's `qualified` operation has no entry in `services`. Graph compile proves the operation *exists*; this proves the plan's own service table *carries* it, so a plan cannot publish a route that the closure check would never see.
- `PLAN-ROUTE-PROFILE` — the route's `profile` disagrees with the profile on its service entry. Without this the two tables could describe the same operation under different semantics and nothing would notice.

Fixing the assertion exposed a real pre-existing defect in `resolve_route_plans`: it read the profile from the route's *own* module. A root route-file route lives on a synthetic module with no capabilities that names another module's qualified operation, so it silently received the `Command` fallback while the service table recorded the declaring module's real profile — route and service table could already disagree before the gate existed. It now resolves through `graph.operations` (the owner map `GRAPH-ROUTEFILE-OP` already proves) exactly as `examples/keel-host-demo/src/graph_routes.rs` did locally; the `Command` fallback remains only for an unresolvable route that no current gate can produce.

Both tables are unchanged in shape, so the canonical plan hash does not move. Two tests pin it: `route_file_route_binds_the_declaring_modules_profile` (fixture `READ`/`alpha.list`/synthetic `routes_web` — `Command` was the old fallback, so reverting the fix fails rather than passes) and the existing golden-snapshot hash test. Executed: `cargo test -p keel-registry --lib` → 131 passed; the reverted-fix negative proof failed with `left: Command, right: Read`; `cargo test -p runtime --test rf11_manifest_to_http_dispatch --features http` → 3 passed.

## Ingress ordering (RF11 item 4)

`ServingPlane::handle` runs, per request, in this order: pin generation → look up route → **authentication** (a route with a required capability and no principal is refused `Authentication`) → **authorization** (verified principal missing the capability is refused `Authorization`) → build the `ServingContext` from the verified principal only → invoke the handler. Every handler lives in the private `HandlerTable` and is only ever called from that function, so there is no alternate transport that reaches execution around the checks.

`serving::ingress_ordering_tests::handler_runs_only_after_authentication_and_capability` proves it with a handler that always reports `handler_ran: true`. With the capability refusal in place, the anonymous and under-privileged requests are refused and the handler is never reached; the privileged request is served and observes exactly the verified capability set. Removing the refusal makes the test fail with the handler's `200` and empty capabilities — so the test bites rather than passes vacuously. Executed: `cargo test -p runtime --lib` → 15 passed, including the fix-reverted negative proof.

Still **open**: nothing compiles the plan's `chain` into `ResolvedBehaviour.policies` in production, and no host wires a `ServingPlane`, so this proves the engine's ordering guarantee rather than a deployed application's middleware sequence.

## Acceptance

For each route: exactly one module/operation binding, exactly one selected handler, deterministic parameter extraction, verified context, policy check, idempotency/transaction boundary where required, and observable correlated result. Negative tests must prove no unknown operation, handler shadowing or direct dispatch bypass can execute.
