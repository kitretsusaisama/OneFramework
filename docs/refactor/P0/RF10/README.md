# RF10 — Host Lifecycle and Provider Integration

**Status:** source fixes applied; Rust tests are authored but not compiled or executed in this environment.

## Integration path

`framework/keel::Keel::prepare()` → `platform/keel-application-host::ApplicationHost` → `platform/keel-lifecycle::LifecycleBoot` → provider `init` / `boot` / `ready` / `shutdown` → frozen `ServiceRegistry` and shared module state → Axum reserved routes and graceful server teardown.

## Source defects addressed in this increment

1. **Readiness was declarative but not enforced.** `Provider::ready()` now runs after all providers boot and before module Ready state or registry freeze is published.
2. **Boot failure required cleanup.** Failed init/boot/readiness attempts roll back attempted providers in reverse order. Rollback errors are appended to the primary provider failure.
3. **No process-host shutdown entry point.** `Host::shutdown()` and `PreparedKeelApplication::shutdown()` now call provider teardown. `serve_with_shutdown()` retains the host, waits for Axum graceful shutdown, and then invokes provider teardown even after parse/bind/server errors.
4. **Dynamic registration mutated a frozen registry.** It now builds an isolated candidate registry and module-state candidate, runs init/boot/readiness there, then commits only after success.
5. **Duplicate service insertion corrupted the prior value.** It now checks `TypeId` before inserting, so refusal does not overwrite the first service.
6. **Dynamic phase regression was permitted.** A provider earlier than the latest started phase is refused.
7. **Host endpoints reported stale lifecycle state.** `/readyz` returns 503 after shutdown; `/_host/modules` exposes the actual booted flag.
8. **Unknown/duplicate module discovery could fabricate/reset state.** `discover` and `advance` now reject blank, duplicate and undiscovered module names.

## Added regression tests (not Rust-executed)

- Provider readiness failure triggers reverse rollback and one-shot boot refusal.
- Shutdown order is reverse startup order and repeated shutdown is harmless.
- Duplicate discovery does not reset a Ready module; transitions on unknown names are rejected.
- Dynamic registration publishes services only after readiness and never unfreezes the live registry.
- Failed dynamic registration does not publish partial service state.
- Duplicate service registration preserves the original `Arc` value.
- Dynamic Foundation provider is refused after Kernel phase has started.
- Host `/readyz` and `/_host/modules` reflect shutdown.

## Explicit unresolved semantics

- `Provider::is_optional()` is present but lifecycle boot currently treats provider failures as mandatory failures. Optional-provider degradation and dependency propagation need a ratified contract and implementation.
- `crates/application::LifecycleEngine` remains a parallel lifecycle/resource-ownership system. It has drain semantics not represented by `ModuleState`; do not delete or silently merge it.
- There is no async `Drop`. Applications using externally managed routers must retain the `PreparedKeelApplication`/`Host` and explicitly invoke shutdown after ingress drains. The consuming `into_router` compatibility path cannot guarantee provider teardown and should not be used for production host management.
- Startup rollback is best-effort: a failed shutdown is reported and state becomes Failed, but no host can force an uncooperative provider to release a resource.

## Acceptance

Compile the affected crates; run lifecycle and host unit tests; prove provider failure at every stage; prove no partial registry publication; prove request drain precedes provider shutdown; exercise Ctrl+C, bind failure, server error and external cancellation; model concurrent `/readyz` and dynamic registration; test optional provider dependency semantics before claiming that interface complete.
