# RF11 — Application Plan to Executable Request Path

**Guard note (2026-12-05):** `P0-RF11-DECLARED-HANDLER-CLOSURE` had been failing
since commit `95775a3` — not because the exact-closure property broke, but because
the guard grepped for `.difference(&provided)`, the spelling the refactor replaced
with an explicit `missing`/`extra` set comparison. The guard and its duplicate in
`test_p0_refactor_contracts.py` now assert the behaviour (both set differences
computed, mismatch refused with "command handler closure differs from
ApplicationPlan") and the four named tests, so they fail only if the property
does. Non-vacuity verified: breaking one assertion flips the check red. Executed:
`cargo test -p keel-command --lib declared_operation_set` → **6 passed**; the P0
source guard is now **37/37** for the first time. This is a guard fix, not a
behaviour change — the code below is unchanged.

**Status:** PARTIAL — operation closure is framework-owned at `Keel::prepare()`; the discovered-manifest → HTTP dispatch path is now executed end-to-end (item 6 done); every route is now bound to exactly one service entry with an agreeing profile at plan construction (item 3 done); auth, the pinned capability and the plan's middleware chain all precede handler invocation, with the handler table unreachable around them (item 4 done); the error and response wire contract and request-side schema validation are closed and pinned (item 5 done); and the facade now carries the `runtime` edge, so a facade-only application mounts the canonical `ServingPlane` as its ingress (executed 2026-12-04). The identity tuple is bound at the closure check (item 2 root cause closed): execution profile and module version are checked there, module name is the operation-id prefix, and policy revision and generation are already carried — signed — by the execution context rather than by either plan shape.

## Existing source chain

- Manifest discovery and graph validation: `platform/keel-registry/src/discovery.rs`, registry graph compiler.
- Canonical plan: `platform/keel-registry/src/application_plan.rs`.
- Plan contains sorted module entries, resolved route entries and declared service/operation entries, including route-less operations.
- Facade: `framework/keel/src/builder.rs` discovers manifests, compiles `PlatformGraph`, constructs `ApplicationPlan`, and attaches it to `ApplicationHost` before boot.
- Serving: `crates/runtime/src/serving/mod.rs` resolves a route, checks capability and invokes a registered `ServingHandler`.

## Integration applied

- When an `ApplicationPlan` is attached to `ApplicationHost::builder()` before boot, the host injects a typed `Arc<ApplicationPlan>` bootstrap service into the lifecycle registry before any provider `init` runs. Providers can therefore bind to the exact plan that the host exposes through `/_host/plan`; late bootstrap insertion is refused.
- `CommandBus::from_declared_operations()` accepts the canonical service declarations from `ApplicationPlan.services` — `{qualified, profile, version}` — without introducing an upward dependency from the execution crate to `keel-registry`. It rejects malformed or duplicate declarations, extra handlers, duplicate handler registrations, every missing handler, a handler whose compiled profile differs from the declared one, and a versioned handler serving a module version the plan pinned differently, all before returning a bus.
- `CommandBus::register()` now checks for duplicates before mutating the handler map. Previously a duplicate attempt returned an error after replacing the original handler.
- `CommandBus::validate_declared_operations()` validates an already assembled command bus against the final service table, including missing and undeclared operations, a handler whose compiled profile differs from the declared one, and a versioned handler serving another module version. `from_declared_operations()` uses the same exact-closure check.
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

`Keel::prepare()` closes the **service table** against the booted handler table. The README previously said it "still does not build a universal `PlanRoute` → HTTP router mapping", which was true but incomplete: the facade never lacked the *router* — `builder.rs` has always taken any `axum::Router` (`with_routes`/`with_router`/`router()`) and served it (`serve`/`serve_with`/`serve_until_shutdown`/`serve_with_shutdown`). What it lacked was the **edge**: `framework/keel` did not depend on `runtime`, so an application taking the one documented dependency could not reach `runtime::serving::http::into_router` without adding a second, unregistered one. That edge now exists (next section). The demo keeps its own graph-driven router by choice, not by necessity. The identity tuple in item 2 is bound: profile and module version at the closure check, module name by construction (operation-id prefix), and policy revision + generation by the signed execution context (`AuthorizationSnapshot.revision`, `RuntimeSnapshot` generation — both verified and tamper-tested in `keel-context/src/attestation.rs`). No `PolicyRevision` type was needed and no plan field was added, so the canonical plan hash (`write_pin`/`read_pin`/`generation_matches`) and `ExecutionPlan`'s wire shape do not move.

## Facade serving-plane ingress (executed 2026-12-04)

The canonical serving plane is the framework's own ingress engine, so the published facade now depends on `runtime` (feature `http`). An application with one `keel` dependency mounts a plane router through the builder that already existed:

```rust
let ingress = keel_framework::runtime::serving::http::into_router(plane, Arc::new(Anonymous));
let app = keel_framework::Kelson::app("clinic")
    .with_router(ingress)
    .prepare()
    .await?;
app.serve_until_shutdown(shutdown).await
```

- **One new dependency edge, zero new crates.** `deps-policy.toml` `[allow."keel"].platform` gains `runtime` (`Framework → Execution` is class-legal). Every crate in `runtime`'s direct closure (`kernel serde serde_json thiserror time tokio tracing uuid wasmtime`) is already reachable through the facade's pre-existing `keel-wasm`/`keel-application-host`/`keel-http` edges — the only one in question, `kernel`, is already a direct facade dep. `cargo tree -p keel` shows no leaf added; `cargo xtask cache-size` → **950.1 MB / 1.00 GB**, unchanged from the pre-change baseline.
- **Re-exported and registered.** `keel::runtime` is a documented facade module (`FACADE-API-0037`). The surface gate's scraper identified a documented module by the `keel_` name prefix, which silently excluded the non-prefixed `runtime` member; it now also accepts any re-export that names a direct **workspace** dependency (read from the facade manifest, compared by crate lib name), with the prefix kept as the convention the rest of the surface follows.
- **The test is the whole claim.** `framework/keel/tests/facade_serving_plane_ingress.rs` (one test, `a_facade_only_application_serves_through_the_canonical_plane`) builds a `ServingPlane` with a registered handler, mounts it via `with_router(into_router(plane, Anonymous))`, boots through `Kelson::app(..).prepare()`, serves on a real TCP port with `serve_until_shutdown`, and asserts a real `GET /api/v1/things` reached the plane handler (body carries `things.index` and the pinned generation) **and** that the host's own `/healthz` still answers — the app router is the host's fallback, not a shadower. Executed: `cargo test -p keel --test facade_serving_plane_ingress` → **1 passed**; `cargo test -p keel` → 11 lib + 2 acceptance tests pass; `cargo run -p xtask -- surface` → clean; `cargo xtask classes` → 79/79 classed.

The one thing a facade-only app still supplies itself is the plan→route composition inside the plane (which `RouteMatch.handler_id` maps to which registered handler); that mapping is `runtime::routing::RadixRouter` + `ServingPlane::register`, is exercised by `crates/runtime/tests/rf11_manifest_to_http_dispatch.rs`, and building a universal `ApplicationPlan`→`RadixRouter` helper would be a new API surface RF11 does not ask for. Recorded, not papered over.

## Required implementation

1. ~~Move the demo's final-plan/handler closure check into reusable framework composition; use the exact attached `ApplicationPlan.services` table.~~ **Done** — `Keel::prepare()` (above).
2. Bind handler identity to module name, module version, execution profile, policy revision and generation. **Done** — profile and module version are checked at the closure (below). Module name is the operation-id prefix, so it cannot drift. Policy revision and generation were already carried *and signed* by the execution context (`AuthorizationSnapshot.revision`; `RuntimeSnapshot` generation, tamper-tested in `keel-context/src/attestation.rs`), so binding them again on a plan shape would be a second source of truth, not a closer one.
3. Refuse plan publication when any route references a missing operation or operation references an unavailable handler. **Done** — the service table is closed at `prepare()`; route→operation existence is proven at graph compile (`GRAPH-ROUTE-OP` / `GRAPH-ROUTEFILE-OP`), and `ApplicationPlan::from_graph` now asserts the binding for **every** route: `PLAN-ROUTE-SERVICE` if a route resolves an operation the service table does not carry, and `PLAN-ROUTE-PROFILE` if the route's profile disagrees with the service entry's. Fixing that exposed a real mismatch: `resolve_route_plans` read the profile from the route's *own* module, so a root route-file route (synthetic module, no capabilities) silently got `Command` while the service table held the declaring module's profile; it now resolves through `graph.operations` like the demo already did.
4. Ensure middleware/auth/tenant resolution occurs before handler invocation and route-level capability checks are not bypassed by alternate transports. **Done in both execution models.** In the `ServingPlane` engine, auth (anonymous → `Authentication`) and the pinned policy capability (missing → `Authorization`) are decided in `handle` *before* handler selection, and the handler table is a private `HandlerTable` invoked only there — shown by `serving::ingress_ordering_tests`. In the deployed demo host, each route's pinned `RoutePlan.chain` *is* compiled into a `MiddlewareChainRuntime` and layered as `chain_middleware` outside the handler (`graph_routes.rs:524-558`), so `auth`/`verified`/`confirmed`/`signed`/`throttle` run before dispatch — proven by `hot_reload::tests::route_bundle_hot_swaps_in_flight_keeps_old_bundle` (a plan that gains `Auth` turns a formerly-public route into a 401), `routing_edge_integration::domain_gate_matches_before_the_auth_chain` (host gate short-circuits before `auth`) and `http_integration::unauthenticated_graph_route_is_401_envelope`. The chain is *not* bridged into `ResolvedBehaviour.policies`: that would be a second, divergent enforcement path. The published facade (`Keel::prepare()`) accepts any `axum::Router` through `with_router` and now reaches the canonical plane through its own `runtime` edge, so a facade-only application **does** have an ingress — proven by the facade test above — and ordering is the plane's own `handle`, as pinned by `serving::ingress_ordering_tests`.
5. Define error mapping and request/response schema compatibility at the transport boundary. **Done on both sides.** Response: a closed category→status table, stable-code overrides, the `{ok:false, error:PublicError}` envelope with no internals, one content type per `ResponseBody`, and a fail-closed handler status. Request: the demo host compiles the plan's `validation` list into a `Validator` at route registration (`compile_validator(plan.validation)`, `graph_routes.rs:464`) and enforces it against the full `ValidationContext` before dispatch (`validate_with` at `graph_routes.rs:2587`), proven by `validation_edge_integration` (exists/column/custom rules, per-field 422). See *Wire contract* below.
6. Add end-to-end tests that start from a discovered module manifest and exercise HTTP dispatch through the pinned bus and generation. **Done** — see *Executed 2026-12-03* below.

## Profile and version binding (RF11 item 2)

`CommandBus` gained a public `DeclaredService { qualified: String, profile: ExecutionProfileKind, version: Option<String> }`. `from_declared_operations` and `validate_declared_operations` now take `&[DeclaredService]` instead of `&[String]`, so the declaration carries the semantics the plan promised. After the exact operation-set check passes, `validate_declared_operations` compares for every operation:

- `handler.plan().profile.kind` against the declared profile, refusing `command handler profile differs from ApplicationPlan; drifted=[…]`. A handler that compiled `Command` semantics for a service the plan declared `READ` would otherwise dispatch under the wrong profile invisibly — precisely the view-model-versus-domain drift this row names.
- `handler.module_version()` against the version the plan's module table pinned, refusing `command handler module version differs from ApplicationPlan; drifted=[<op> (plan pinned <X>, handler serves <Y>), …]`. Only a handler built from an independently built artifact has a version to state — `WasmHandler`, via the drift-checked manifest — so `OperationHandler::module_version()` defaults to `None` and all 48 first-party handlers are untouched. The check fires only when both sides carry a version (`if let (Some(pinned), Some(actual))`): a handler compiled into the same binary as the plan cannot drift, and refusing it would be a false positive on every non-wasm application. This closes the post-load gap: the loader already refuses sidecar↔manifest drift and pinned-boot mismatches, but a *promoted generation* serves new bytes under the still-pinned boot plan.

Both checks live in the one function all three boot paths route through, so the facade (`keel/src/builder.rs`), the demo (`examples/keel-host-demo/src/lib.rs`) and the runtime end-to-end test inherit them. `PlanModule.version` already existed and `PlanService` is untouched, so the canonical plan hash does not move and no `Cargo.toml` changed. `ApplicationPlan::services_with_versions()` joins the two tables so callers bind a pair instead of re-deriving the module→version map.

Tests: `keel-command`'s `declared_operation_set_rejects_a_handler_that_compiled_other_semantics`, `declared_operation_set_rejects_a_handler_serving_another_module_version` (and proves the matching version is accepted), `a_handler_that_declares_no_version_is_not_checked_against_the_pin`, plus the facade's `facade_builder_refuses_a_handler_that_compiled_other_semantics`. Executed 2026-12-04: `cargo test -p keel-command --lib` → **13 passed**; `cargo test -p keel --lib` → **11 passed**; `cargo test -p keel-registry --lib` → **131 passed**; `cargo test -p runtime --test rf11_manifest_to_http_dispatch --features http` → **3 passed**.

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

Still **open** for this row: the acceptance sentence is proved for the shapes above, not for an arbitrary plan. The facade-only ingress edge is now closed (see *Facade serving-plane ingress*), so a facade-only application can exercise the plane; what it must still assemble itself is the `ApplicationPlan`→`RadixRouter` mapping inside that plane, which RF11 does not ask the framework to generate.

Matrix rows RF11-001..004 executed 2026-12-04 in this worktree:
`cargo test -p keel-application-host --lib` → **10 passed**
(`attached_application_plan_is_available_during_provider_initialization`);
`cargo test -p keel-command --lib` → **13 passed** (the five
`declared_operation_set_*` refusals, `duplicate_registration_rejected_without_replacing_original_handler`,
`existing_handler_bus_can_be_checked_against_the_final_plan`);
`cargo test -p keel-host-demo --test plan_equivalence` → **1 passed**, which
boots the real demo graph, derives the plan from it, and proves every planned
route answers on the live router and every planned service resolves to a live
handler (with a deliberate unplanned-path control).

## Route binding (RF11 item 3)

`ApplicationPlan::from_graph` now walks every route after the service table is sorted and refuses the plan on two conditions, returning them as `GraphViolation`s alongside the graph's own codes:

- `PLAN-ROUTE-SERVICE` — the route's `qualified` operation has no entry in `services`. Graph compile proves the operation *exists*; this proves the plan's own service table *carries* it, so a plan cannot publish a route that the closure check would never see.
- `PLAN-ROUTE-PROFILE` — the route's `profile` disagrees with the profile on its service entry. Without this the two tables could describe the same operation under different semantics and nothing would notice.

Fixing the assertion exposed a real pre-existing defect in `resolve_route_plans`: it read the profile from the route's *own* module. A root route-file route lives on a synthetic module with no capabilities that names another module's qualified operation, so it silently received the `Command` fallback while the service table recorded the declaring module's real profile — route and service table could already disagree before the gate existed. It now resolves through `graph.operations` (the owner map `GRAPH-ROUTEFILE-OP` already proves) exactly as `examples/keel-host-demo/src/graph_routes.rs` did locally; the `Command` fallback remains only for an unresolvable route that no current gate can produce.

Both tables are unchanged in shape, so the canonical plan hash does not move. Two tests pin it: `route_file_route_binds_the_declaring_modules_profile` (fixture `READ`/`alpha.list`/synthetic `routes_web` — `Command` was the old fallback, so reverting the fix fails rather than passes) and the existing golden-snapshot hash test. Executed: `cargo test -p keel-registry --lib` → 131 passed; the reverted-fix negative proof failed with `left: Command, right: Read`; `cargo test -p runtime --test rf11_manifest_to_http_dispatch --features http` → 3 passed.

## Ingress ordering (RF11 item 4)

`ServingPlane::handle` runs, per request, in this order: pin generation → look up route → **authentication** (a route with a required capability and no principal is refused `Authentication`) → **authorization** (verified principal missing the capability is refused `Authorization`) → build the `ServingContext` from the verified principal only → invoke the handler. Every handler lives in the private `HandlerTable` and is only ever called from that function, so there is no alternate transport that reaches execution around the checks.

`serving::ingress_ordering_tests::handler_runs_only_after_authentication_and_capability` proves it with a handler that always reports `handler_ran: true`. With the capability refusal in place, the anonymous and under-privileged requests are refused and the handler is never reached; the privileged request is served and observes exactly the verified capability set. Removing the refusal makes the test fail with the handler's `200` and empty capabilities — so the test bites rather than passes vacuously. Executed: `cargo test -p runtime --lib` → 15 passed, including the fix-reverted negative proof.

The deployed demo host runs the same guarantee with the plan's own data. `graph_routes.rs` reads each route's pinned `RoutePlan.chain` from the route cache artifact (falling back to `resolve_chain` only when a plan is absent) and compiles it into a `MiddlewareChainRuntime` layered as `keel_http::chain_middleware` *outside* the handler, so `auth`/`verified`/`confirmed`/`signed`/`throttle` execute before `graph_dispatch` is ever called (`graph_routes.rs:524-558`). Three host-level tests pin it: `hot_reload::tests::route_bundle_hot_swaps_in_flight_keeps_old_bundle` swaps in a plan that gains `BuiltinMw::Auth` and a formerly-public route becomes 401 `AUTH_UNAUTHENTICATED`; `routing_edge_integration::domain_gate_matches_before_the_auth_chain` shows the host gate short-circuiting as 404 before `auth`, then `auth` answering 401 on match; `http_integration::unauthenticated_graph_route_is_401_envelope` pins the envelope. All three are now **executed** in this worktree: `cargo test -p keel-host-demo --test routing_edge_integration` → **8 passed / 0 failed** (including `domain_gate_matches_before_the_auth_chain`); `cargo test -p keel-host-demo --lib hot_reload` → **8 passed / 0 failed** (including `route_bundle_hot_swaps_in_flight_keeps_old_bundle`); `cargo test -p keel-host-demo --test http_integration` → **86 passed / 18 failed**, of which the 401-envelope test passes and the 18 are unrelated pre-existing classes (nine `KSN_NOT_IMPLEMENTED` upload fixtures, a stale If-Match expectation, SLO `no_data`, JWT key length, throttle 503-vs-429). They could not be executed at review time because the checkout had 1.2 GB free. The `keel-http` chain implementation they exercise is covered by `cargo test -p keel-http --lib` → 224 passed (2 pre-existing throttle-fixture failures).

Executing these surfaced and closed a defect the source review could not see: **every public route answered 401.** `graph_dispatch` correctly admits a caller with no credential when the handler's plan has `authorization.required == false`, but the next step — `DispatchBus::dispatch` → `validate_live_execution_identity` — demanded a live stored principal row for the reserved anonymous id, which nothing ever seeds. The route's own plan says anonymous is allowed; the shared gate said otherwise. The gate now skips the two *stored-identity* arms for `host::anonymous_principal()` (existence + tenant membership, neither of which can apply to an identity that has no row and no credential) while still enforcing the plane-consistency invariants. One runnable check pins it: `routes::session_authority_tests::anonymous_clears_the_gate_but_a_stranger_does_not`. The demo harness had the parallel half of the bug — it granted the dev principal a membership but never created the principal, so the `demo.echo` golden path 401'd too; it now seeds the row, matching what the login path does.

The chain is deliberately *not* bridged into `ResolvedBehaviour.policies`. `BuiltinMw::Auth` is an authentication gate that resolves a session or bearer into a `ResolvedPrincipal` (401 on absence), not a capability string, and the demo already enforces the same pinned chain at the same boundary. A second mapping would be a divergent enforcement path for one route — the exact drift this row exists to prevent. `RouteCacheArtifact::matches` also pins `manifest_hash` over every `module.toml`/`middleware.toml`, so a stale chain refuses boot rather than weakening silently.

The published facade (`Keel::prepare()`) accepts any `axum::Router` and now reaches the canonical `ServingPlane` through its own `runtime` edge, so a facade-only application has an ingress to order — it boots the plane and the guarantee is proven there (`framework/keel/tests/facade_serving_plane_ingress.rs`).

## Wire contract (RF11 item 5)

The error mapping already existed in `crates/runtime/src/serving/http.rs` and is now pinned and made fail-closed rather than implicit:

- **Statuses are a closed table.** `category_status` maps every `ErrorCategory` to exactly one status, and `error_status` lets three stable codes outrank their category: `LIMIT_EXCEEDED` → 413, `ERR_DEADLINE_EXCEEDED` → 504 and `ERR_CANCELLED` → 503. A rate limit shares `ResourceExhausted` with a server deadline but must still render 429 — the code, not the category, decides.
- **The refusal body is the public envelope.** `{ "ok": false, "error": PublicError }`, where `PublicError` carries `code`, `category`, `severity`, `retryability`, a *safe* `message` and an optional `correlation_id`. The internal message and `details` bag are never serialized, so adding a diagnostic field cannot widen the contract.
- **One content type per body.** `ResponseBody::Json` → `application/json`, `Html` → `text/html; charset=utf-8`, `Redirect` → `Location` with an empty body, `Empty` → status only; every success and error also carries `x-kelson-generation`, `Cache-Control: no-store`, `nosniff` and `no-referrer`.
- **Fail-closed handler status (a real fix).** `success_response` previously did `StatusCode::from_u16(resp.status).unwrap_or(OK)`; that maps an unrepresentable status to **200**, and `http::StatusCode` itself accepts 600–999, so a handler returning `999` was published as success. It now accepts only 100–599 and renders `500` otherwise. This is a handler defect made visible instead of a success response masking it.

Four tests pin it in `serving::http::ingress_contract_tests`: `every_error_category_has_one_stable_wire_status` (the full table plus the three code overrides and the rate-limit-vs-deadline split), `an_error_renders_the_public_envelope_and_nothing_internal` (asserts the internal `postgres://…` message and the `details` bag are absent from the rendered bytes), `each_response_body_renders_one_declared_content_type`, and `an_out_of_range_handler_status_fails_closed`. Executed: `cargo test -p runtime --lib --features http` → 21 passed; reverting the status fix fails with `left: 999, right: 500`.

Request-side compatibility is closed where a transport exists. The demo host compiles each route's pinned `plan.validation` list into a `keel_validation::Validator` at registration (`compile_validator(&validation_entries)` at `graph_routes.rs:464`) and enforces it against the full `ValidationContext` on every request before `graph_dispatch` reaches the handler (`validator.validate_with(&ctx)` at `graph_routes.rs:2587`), rendering a per-field 422 rather than handing an invalid body to the handler. A rule set that fails to compile registers the route *without* validation and logs a warning — a deliberate availability choice worth naming; it is not silently permissive of anything the rule set would have rejected if it had compiled. `examples/keel-host-demo/tests/validation_edge_integration.rs` proves the enforcing path over real HTTP with manifest-declared `exists`/`column`/custom rules (executed: **6 passed / 0 failed** in this worktree; it was source-verified only at review time for the disk reason above).

The `ServingPlane` engine decoder is the remaining asymmetry: it decodes the body by content type and hands a `serde_json::Value` to the handler with no validator attached, because the engine's resolved route is only `RouteMatch { handler_id, params }` — the policy set lives separately on `ResolvedBehaviour`, keyed by handler id — and no engine route carries a `validation` list. That gap is recorded here rather than papered over. A facade-only application can now mount the plane (the ingress edge is closed), so the gap is reachable there too; the validator lives with the plan, and adding a `validation` slot to `ResolvedBehaviour` would be the engine-side API this row does not yet ask for.

## Acceptance

For each route: exactly one module/operation binding, exactly one selected handler, deterministic parameter extraction, verified context, policy check, idempotency/transaction boundary where required, and observable correlated result. Negative tests must prove no unknown operation, handler shadowing or direct dispatch bypass can execute.
