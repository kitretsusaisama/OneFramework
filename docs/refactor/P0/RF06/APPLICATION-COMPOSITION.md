# RF06 — Unified Application Composition

## Supported developer entry point

```rust
use keel_framework::prelude::*;

#[tokio::main]
async fn main() -> Result<(), AppError> {
    Kelson::app("clinic")
        .configuration("config")
        .discover_modules(".")
        .run()
        .await
}
```

The facade remains the only supported app-facing dependency. Internal implementation crates are not application dependencies.

## Intended composition chain

`Kelson::app` / `Keel::application` → `Keel::prepare` → module discovery → `PlatformGraph::compile` → `ApplicationPlan::from_graph` → `ApplicationHost::builder` → lifecycle provider boot → `PreparedKeelApplication` → host routes plus application router → graceful serving/shutdown.

## Source bug fixed in this increment

Before this patch, `discover_modules(path)` only stored the path. `prepare()` ignored it and always compiled `PlatformGraph::compile(Vec::new())`. The result was a healthy-looking host with an empty application plan even when modules were present or malformed. The handbook explicitly documented this gap.

The patch:

1. Renames the internal stored path to `application_root` and defaults it to `.`.
2. Documents that the configured path is the application root containing `modules/`, `applications/`, `packages.toml` and/or `routes/`.
3. Rejects a missing/non-directory application root.
4. Calls the canonical `keel_registry::discover_manifests` function.
5. Compiles the discovered manifests through `PlatformGraph::compile`.
6. Converts discovery and graph violations into validation errors; it does not silently fall back to an empty graph.
7. Builds the canonical `ApplicationPlan` and attaches it before host boot.

## Regression tests added

- `facade_builder_discovers_modules_and_pins_them_in_the_application_plan`
- `facade_builder_rejects_a_missing_application_root`
- `facade_builder_fails_closed_on_a_malformed_module_manifest`
- `facade_builder_rejects_conflicting_duplicate_module_declarations`
- Registry discovery rejects a module-directory symlink escaping the application root.
- Registry discovery rejects a route-file symlink escaping the application root.

Rust tests have not been executed in this environment because `cargo`/`rustc` are absent. They are source changes awaiting compiler validation.

## Remaining RF06 gaps

- `with_http()` and `with_observability()` are now deprecated compatibility no-ops. HTTP is enabled by the current host; observability requires explicit provider registration. A future major API can remove these methods after a compatibility window.
- `crates/application::ApplicationBuilder` remains a second application/lifecycle abstraction. Its business role must be separated from process-level host composition or bridged/deprecated after consumer tests.
- Configuration fallback behavior for a missing explicit config path needs a documented policy (default fallback vs fail-closed).
- Application route registration and manifest route-plan execution need a verified end-to-end route-to-handler binding test; attaching a plan is not itself proof of handler dispatch.
- The module manifest path must be resolved relative to a stable application root, not ambient process CWD after startup.
- `resolve_contained` is a canonical-path check followed by ordinary file reads; it does not eliminate a TOCTOU race if an untrusted actor can mutate the application tree between validation and open. Production module roots must be immutable/operator-controlled until descriptor-relative no-follow opening is implemented and qualified.

## RF06 test cases

| ID | Scenario | Expected result |
|---|---|---|
| APP-001 | Valid module under `modules/<name>/module.toml` | Plan contains exact module name/version |
| APP-002 | Valid module under `applications/<name>/module.toml` | Plan contains exact module |
| APP-003 | Root `packages.toml` points to reviewed sidecar | Indexed manifest appears exactly once |
| APP-004 | Malformed TOML | Preparation refuses with validation error |
| APP-005 | Conflicting duplicate module names | Graph compilation refuses; no first/last-wins behavior |
| APP-006 | Missing indexed manifest | Discovery refuses; module is not silently omitted |
| APP-007 | Missing application root | Preparation refuses |
| APP-008 | Invalid graph dependency/cycle | Preparation refuses and reports stable graph code |
| APP-009 | Deterministic discovery order | Equivalent source tree produces identical plan bytes/hash |
| APP-010 | Plan is attached before host boot | `/_host/plan` returns the same canonical hash |
| APP-011 | Provider boot failure | Host startup refuses; no readiness published |
| APP-012 | Application defines `/healthz` | Reserved host route cannot be shadowed |
| APP-013 | Application route fallback | Non-reserved route reaches application router |
| APP-014 | Shutdown signal | HTTP server drains and terminates gracefully |
| APP-015 | Deprecated observability no-op called | Deprecation is visible; no provider is falsely implied to exist |
| APP-016 | Deprecated HTTP no-op called | Deprecation is visible; HTTP remains host-default behavior |
| APP-017 | Generated app uses facade only | Clean consumer compiles without direct internal package dependencies |
| APP-018 | Working directory differs from application root | Explicit root still resolves modules/packages/routes consistently |
| APP-019 | Module directory symlink escapes root | Discovery refuses with `REGISTRY-PATH-ESCAPES-ROOT` |
| APP-020 | Route file symlink escapes root | Discovery refuses with `REGISTRY-PATH-ESCAPES-ROOT` |
