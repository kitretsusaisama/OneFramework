# 5. Application development and boot lifecycle

## 5.1 Application composition responsibilities

An application owns its domain behavior and product experience. It declares which modules, providers, routes, identity mechanisms, storage backends and external adapters it uses. EGHIL supplies the reusable contracts, lifecycle, runtime and platform services.

A typical application has:

- a **composition root** (binary `main` or host builder) that loads configuration and constructs providers;
- **domain modules** that define operations, domain models, validation and authorization requirements;
- **transport adapters** that expose operations over HTTP, realtime, MCP or another boundary;
- **infrastructure adapters** that connect repositories, transactions, cache, storage, mail and messaging;
- **workers** that process durable jobs, outbox/inbox events and workflows;
- **tests** for domain behavior, policy, adapters, migrations, concurrency and failure recovery.

The framework facade is the supported application entry point. Do not make the application depend directly on every granular platform package simply because those packages exist; prefer public facade exports and adapter ports. A direct low-level dependency should have a reason and should be recorded under the current dependency policy.

## 5.2 Boot and provider lifecycle

The application host builds on the lifecycle provider model. Providers are ordered by lifecycle phase and populate a typed service registry. A provider should validate its own configuration, create its resources, publish the service(s) it owns and fail boot if a critical prerequisite is absent. Shutdown should release resources and respect bounded drain deadlines.

Conceptual boot sequence:

```mermaid
sequenceDiagram
  participant Main as Application main
  participant Config as Config loader
  participant Graph as Manifest / graph compiler
  participant Host as ApplicationHost
  participant P as Providers
  participant Router as HTTP host
  Main->>Config: Load defaults + file + env
  Config-->>Main: FrozenConfig
  Main->>Graph: Resolve manifests and validate graph
  Graph-->>Main: ApplicationPlan
  Main->>Host: Build host with plan
  Host->>P: Init providers by lifecycle phase
  P-->>Host: Typed ServiceRegistry
  Host-->>Main: Booted Host
  Main->>Router: Compose host routes + application routes
  Router-->>Main: Serve until shutdown
  Main->>Host: Drain and stop providers
```

That sequence describes the intended composition. The P0 facade fix now consumes the configured application root, discovers manifests through the canonical registry and compiles the graph before host boot. This validates declarations and attaches the plan; it does not, by itself, prove that every declared route is bound to an executable handler or that every WASM module participates in a no-rebuild generation swap. `your-app/apps/api` still explicitly constructs its application modules at compile time. The host demo contains a wider composition example.

## 5.3 Public facade pattern

`framework/eghil/src/lib.rs` is the authoritative list of public re-exports. `Eghil::application(name)` and `Eghil::app(name)` establish application identity. The builder offers configuration path/programmatic config, application-root setting and module discovery, provider registration, route/router registration, preparation, run and shutdown-aware serving methods. `discover_modules(path)` accepts the application root, not the nested `modules/` directory.

Example shape:

```rust
let app = Eghil::application("orders")
    .configuration("config")
    .with_provider(MyDatabaseProvider::new())
    .with_routes(|router| router.merge(orders_router()));

let prepared = app.prepare().await?;
let router = prepared.into_router();
```

`MyDatabaseProvider` and `orders_router` above are placeholders for application-owned code. The call shape is illustrative; verify exact trait bounds against the current source. A provider should not be added solely to hide an unreviewed side effect or construct a global singleton.

## 5.4 Domain boundaries and operations

Model business behavior as explicit operations, normally commands for state transitions and queries for reads. Operations should declare:

- stable operation identifier;
- operation kind/profile;
- required capability/permission;
- input validation and canonicalization;
- context requirements (principal, tenant, resource scope, correlation and deadline);
- idempotency semantics for mutating/retryable work;
- transaction requirements and side-effect behavior;
- audit and telemetry classification.

`examples/eghil-example-reference` demonstrates `ExecutionPlan`, `OperationHandler`, `ExecutionContext`, `PolicyEngine`, `CommandBus`, in-memory execution backend, mutation records and outbox messages. It is a useful teaching example for the shape of the pipeline. Its `AppointmentStore` is process-local memory and the search engine is in-memory: it is not a production persistence example.

## 5.5 Module manifest and application plan

A module manifest is a declarative description of a module's identity and declared capabilities/operations, dependencies, routes and policy surface. The registry validates a set of manifests and compiles a `PlatformGraph`; an `ApplicationPlan` derives from the graph and middleware catalog. The plan is the input to the host/application composition path.

Manifest validation should reject unknown fields, invalid names/versions, unresolved dependencies, duplicate or conflicting declarations and unsupported capability references. Do not bypass graph validation by constructing handlers directly in a production host if the route/operation contract is intended to be governed by the manifest.

The exact current examples are `examples/eghil-example-reference/module.toml` and module sidecars under `examples/app-*`. `packages.toml` also indexes WASM artifacts and their reviewed sidecar manifests; artifact name/version/path and manifest identity must remain aligned.

## 5.6 Dependency injection and service registry

The lifecycle service registry is typed. A provider publishes a concrete service under a type identity; consumers request that exact type. Avoid stringly typed global registries, ambient mutable state and duplicated instances of security-critical stores. For each service record:

- owning provider and lifecycle phase;
- criticality (boot-blocking or optional/degraded);
- configuration source and secret requirements;
- shutdown/drain behavior;
- health/readiness conditions;
- whether it is process-local, durable, replicated or externally managed.

## 5.7 Application lifecycle and readiness

A booted process is not automatically ready to serve every operation. Readiness should require the dependencies needed for the operation classes that will be admitted: for example database access, signing/verifier state, worker claim broker, storage, trust roots or module artifacts. Liveness means the process can still make progress or restart; readiness means it is safe to route relevant work to it. Keep the two meanings separate.

On shutdown:

1. Stop accepting new work.
2. Stop acquiring new leases/claims.
3. Drain in-flight requests and operations within bounded deadlines.
4. Finish or safely abandon work according to lease/fence state.
5. Flush outbox/telemetry where permitted and bounded.
6. Close pools and provider resources.
7. Exit without bypassing durable recovery state.

## 5.8 Application implementation checklist

- Use the facade for ordinary app contracts.
- Explicitly wire authentication before tenant resolution.
- Bind tenant identity to verified credentials.
- Define commands/queries with capability requirements.
- Use transactions for writes and transactional outbox for asynchronous side effects.
- Use durable adapters, not in-memory defaults, for production workflows.
- Validate request payloads and normalize errors at the HTTP boundary.
- Add migration tests, concurrency tests and failure-injection tests for durable invariants.
- Provide health/readiness and graceful shutdown behavior.
- Document user-facing flows at the application layer; EGHIL itself does not provide universal screens.
