# Crate catalogue

Every member of the workspace, with the package name its `Cargo.toml` declares
and the description it ships. Descriptions come from each crate's own
`description` field — if one is wrong, fix it there, not here.

**Reading the table:** the *Directory* is the path in the repository; the
*Cargo package* is what you put in a `[dependencies]` table. They differ for the
integration packages: `crates/adapters` is the package `adapters`, while
`platform/keel-engine` is the package `keel-engine`.

## Dependency direction

The dependency policy (`cargo xtask dep-rules`) enforces a class matrix. The
short version, by layer:

```
facade (keel)
   └─ application kernel:  kernel, keel-core, keel-contracts, keel-context
        └─ execution:      keel-engine, keel-command, keel-jobs, keel-lifecycle
             └─ security:  keel-identity, keel-policies, keel-scopes
                  └─ adapters:  adapters (Postgres, MySQL, broker, storage)
```

An arrow points from a lower-trust to a higher-trust layer. The facade may not
reach the adapters or operator internals — `cargo xtask surface` fails if it
does. A violation is a build error, not a review comment.

## Workspace members, by group

### Umbrella facade

| Directory | Cargo package | Description |
|---|---|---|
| `framework/keel` | `keel` | Kelson framework umbrella: the one dependency an application needs - re-exports the published framework surface |

### Integration packages (`crates/`)

| Directory | Cargo package | Description |
|---|---|---|
| `crates/adapters` | `adapters` | Kelson infrastructure adapters: database, message broker, object storage, telemetry, and external integrations. |
| `crates/application` | `application` | Kelson application DI kernel: the service container (singleton/scoped/transient) the application host boots. |
| `crates/build` | `build` | Kelson semantic change planning and build-observation primitives. |
| `crates/control` | `control` | Kelson control plane: activation coordination, desired state, generation management, fleet reconciliation, and rollout. |
| `crates/kernel` | `kernel` | Kelson stable kernel: minimal trusted foundation, error contracts, lifecycle, and identity primitives. |
| `crates/platform-services` | `platform-services` | Kelson platform services: tenancy, identity, authorization, configuration, routing, persistence, events, jobs, and workflows. |
| `crates/release` | `release` | Kelson release & trust: release manifests, artifact verification, compatibility, signatures, and provenance. |
| `crates/runtime` | `runtime` | Kelson runtime engine: request, job, component, and generation execution. |
| `crates/testkit` | `testkit` | Kelson testkit: reusable test fixtures, deterministic clocks, fake providers, fault injection, and conformance utilities. |

### Platform crates (`platform/`)

| Directory | Cargo package | Description |
|---|---|---|
| `platform/keel-adapter-kit` | `keel-adapter-kit` | Kelson infrastructure adapter contracts, lifecycle, resilience, credential rotation and conformance. |
| `platform/keel-agents` | `keel-agents` | Kelson agent runtime (item 33, L48): agent -> tool -> execution. Agents run under the caller's principal; capability/scope/policy apply unchanged. |
| `platform/keel-application-host` | `keel-application-host` | The public boot path: ApplicationHost::builder() over keel-lifecycle, the Application Plan carrier and the reserved host routes |
| `platform/keel-audit` | `keel-audit` | Kelson Sentinel: audit event schema, retention policy, verification/tamper report models. |
| `platform/keel-buffer` | `keel-buffer` | Kelson Sentinel: bounded buffers, durability classes, disk-backed WAL with checksummed replay, backpressure. |
| `platform/keel-cache` | `keel-cache` | Kelson framework: named cache ports (identity/authorization/config/reference/query/edge). |
| `platform/keel-client` | `keel-client` | Kelson AI client contract (item 33, L47, D-67): AiClient port + deterministic stub provider. Live providers plug in behind the port. |
| `platform/keel-command` | `keel-command` | Kelson framework: command bus — registry + dispatch through the execution engine. |
| `platform/keel-composition` | `keel-composition` | Kelson Application Composition Manifest (ACM), deterministic resolver, C0-C5 extension precedence, and delta graphs (P8, L-10). |
| `platform/keel-configuration` | `keel-configuration` | Kelson typed configuration: defaults <- file <- env, with boot-time secret asserts |
| `platform/keel-context` | `keel-context` | Kelson TCB: active execution context, untrusted versioned snapshots and builder. |
| `platform/keel-contract` | `keel-contract` | The module seam's data contract: argument shapes, the reply envelope, and the one dispatcher both sides of the WASM import world agree on (ADR 0020). |
| `platform/keel-contracts` | `keel-contracts` | Kelson TCB: public contract traits — Command, Query, Event, Job, Resource, authorization ports. |
| `platform/keel-core` | `keel-core` | Kelson TCB: typed ids, AppError protocol, planes, profiles, revisions, delta stones. |
| `platform/keel-deployment` | `keel-deployment` | Kelson enterprise control plane: deployment model — release manifest, build matrix, promotion states. |
| `platform/keel-elevation` | `keel-elevation` | Kelson security: elevation leases (P4/P5) — explicit, time-bounded, audited cross-plane access. |
| `platform/keel-engine` | `keel-engine` | Kelson TCB: ExecutionPlan, execution engine, ports, in-memory backend. |
| `platform/keel-entities` | `keel-entities` | Kelson framework: data model + relationship contracts (blueprint L15/L16). |
| `platform/keel-events` | `keel-events` | Kelson framework: event model + listener declarations + outbox contract. |
| `platform/keel-export` | `keel-export` | Kelson Sentinel: exporter fabric (console, file, OTLP/HTTP-JSON, HTTP, syslog) with circuit breakers and retry budgets. |
| `platform/keel-feature-flags` | `keel-feature-flags` | Kelson enterprise control plane: feature flags with rollouts, overrides and per-execution snapshots. |
| `platform/keel-http` | `keel-http` | Kelson framework: MVVM presentation adapter — axum, envelope, problem+json, view models. |
| `platform/keel-http-client` | `keel-http-client` | Kelson services: outbound HTTP client port (timeout, retry, redaction) with a reqwest adapter. |
| `platform/keel-identity` | `keel-identity` | Kelson security: Principal / Actor / Membership / Credential / Session types + argon2 + OTP. |
| `platform/keel-integrity` | `keel-integrity` | Kelson audit hash-chain primitives (sha2) + HMAC batch signing; consumable by data/execution layers (D-74). |
| `platform/keel-jobs` | `keel-jobs` | Kelson framework: durable executions (jobs are executions, not queue items). |
| `platform/keel-lifecycle` | `keel-lifecycle` | Kelson TCB: ApplicationHost, Provider lifecycle, typed service registry. |
| `platform/keel-logging` | `keel-logging` | Kelson framework: Sentinel (S5) telemetry runtime — event bus, DAG, policy, WAL, exporters, incidents — plus the S1 logging API (LogConfig, redaction, ChainSink). |
| `platform/keel-mcp` | `keel-mcp` | Kelson MCP surface (item 34, L49): tool manifests generated from Command/Query contracts; MCP calls enter the same ToolSpec -> operation -> Engine path, so authorization is unchanged. |
| `platform/keel-metrics` | `keel-metrics` | Kelson Sentinel: metrics registry, cardinality protection, Prometheus text exposition, cost counters. |
| `platform/keel-notifications` | `keel-notifications` | Kelson framework: notification ports — SMS / mail / push. |
| `platform/keel-ownership` | `keel-ownership` | Kelson security: ownership graph — who owns the resource (separate from scope). |
| `platform/keel-pipeline` | `keel-pipeline` | Kelson Sentinel: telemetry processing DAG (normalize, classify, enrich, redact, fingerprint, sample, dedupe, correlate, route). |
| `platform/keel-policies` | `keel-policies` | Kelson security: capability model, AccessSnapshot, ALLOW conjunction, revision cache. |
| `platform/keel-query` | `keel-query` | Kelson framework: query side — pagination contract + projection/report markers. |
| `platform/keel-realtime` | `keel-realtime` | Kelson services: realtime broadcasting hub with WebSocket + SSE transports (axum). |
| `platform/keel-registry` | `keel-registry` | Kelson TCB: module manifests (module.toml), PlatformGraph compilation + validation. |
| `platform/keel-repo-appointments` | `keel-repo-appointments` | Host-side contract of the appointments module: record, model, store, binding resolver, notifications |
| `platform/keel-repo-consents` | `keel-repo-consents` | MNC-022: the consent ledger — grants, revocations, and the dispatch gate's store |
| `platform/keel-repo-oauth2` | `keel-repo-oauth2` | Host-side contract of the oauth2 module: client record, client store, handler bundle carrier |
| `platform/keel-repo-orders` | `keel-repo-orders` | Host-side contract of the Orders & Invoicing bounded context: aggregate, value objects, domain events, model, store, provider |
| `platform/keel-runtime-control` | `keel-runtime-control` | Kelson runtime control plane: candidate validation, activation journal, rollout state (ADR 0028). |
| `platform/keel-runtime-data-plane` | `keel-runtime-data-plane` | Kelson runtime data plane: the pinned RuntimeSnapshot generation and its cell (ADR 0028). |
| `platform/keel-scheduler` | `keel-scheduler` | Kelson scheduling: deterministic recurring-execution contracts (schedules become durable jobs) |
| `platform/keel-scopes` | `keel-scopes` | Kelson security: scope graph + effective-scope computation. |
| `platform/keel-sdk` | `keel-sdk` | Guest-side SDK for WASM application modules: host-backed implementations of the contract traits plus the module entry scaffolding. |
| `platform/keel-search` | `keel-search` | Kelson search contract (item 32, L45/L46): Searchable/SearchQuery/SearchResult/Facet/VectorQuery/HybridQuery + in-memory engine. |
| `platform/keel-sessions` | `keel-sessions` | Kelson security: opt-in server sessions (REQUEST lifetime backing) with idle + absolute TTL enforcement. |
| `platform/keel-storage` | `keel-storage` | Kelson framework: storage port (documents, images, exports). |
| `platform/keel-telemetry` | `keel-telemetry` | Kelson Sentinel: telemetry event model (envelopes, schema versioning, classification, fingerprinting, plugin registry). |
| `platform/keel-tenancy` | `keel-tenancy` | Kelson enterprise control plane: tenancy service (resolution, plan/status enforcement, TENANT lifetime scope). |
| `platform/keel-tokens` | `keel-tokens` | Kelson security: hashed single-use TTL tokens (api/reset/verify) + password reset flows. |
| `platform/keel-tools` | `keel-tools` | Kelson AI tool contract (item 33/34): tools bind names to operations with capability metadata; generated from Command/Query contracts. |
| `platform/keel-tracing` | `keel-tracing` | Kelson Sentinel: span model, causality, W3C traceparent, adaptive sampling. |
| `platform/keel-transaction` | `keel-transaction` | Kelson execution contracts: transaction options/isolation, Tx ports, advisory + FOR UPDATE lock helpers (SQL lives in data/postgres). |
| `platform/keel-validation` | `keel-validation` | Kelson framework: boundary validation primitives for Request ViewModels. |
| `platform/keel-views` | `keel-views` | Kelson framework: zero-dep interpreted-AST views engine (Wave 2) - Blade-familiar directives over a JSON context, deliberately superseding arbitrary PHP eval. |
| `platform/keel-wasm` | `keel-wasm` | WASM plugin runtime: fuel-metered wasmtime sandbox, kelson_manifest()/kelson_call() guest ABI, fail-closed import surface. |

### Tooling (`tooling/`)

| Directory | Cargo package | Description |
|---|---|---|
| `tooling/keel-console` | `keel-console` | Kelson CLI: doctor, check, graph, migrations, seed, keys, maintenance, queues and the operational parity surface |
| `tooling/keel-module-marker` | `keel-module-marker` | — |
| `tooling/keel-templates` | `keel-templates` | Kelson project templates: the files `kelson new` materializes, embedded so an installed console generates projects with no checkout on disk. |
| `tooling/keel-testkit` | `keel-testkit` | Kelson testkit v1: TestApp harness, fakes, time control, factory primitives (item 28, L58). |
| `tooling/kelson-cli` | `kelson-cli` | Standalone Kelson product CLI (`kelson new/dev/check/doctor/explain/outdated/upgrade/release`, L-11). |

### Automation (`automation/`)

| Directory | Cargo package | Description |
|---|---|---|
| `automation/keel-analyzer` | `keel-analyzer` | Kelson architecture analyzer: dependency-matrix enforcement (11-SPEC §9, gate G07) |
| `automation/keel-codegen` | `keel-codegen` | Kelson codegen: module scaffolding templates (kelson make:module, 11-SPEC §8 module tree) |

### Example hosts and modules (`examples/`)

| Directory | Cargo package | Description |
|---|---|---|
| `examples/app-appointments` | `app-appointments` | Clinic appointments: book, cancel, list |
| `examples/app-counter` | `app-counter` | Counter module: increment, decrement, get with storage and notifications (Phase 5 complex module proof) |
| `examples/app-echo` | `app-echo` | Echo module: returns input unchanged (Phase 5 third-party module proof) |
| `examples/app-oauth2` | `app-oauth2` | OAuth2 authorization server: authorize, token, revoke, client registry |
| `examples/app-orders` | `app-orders` | Orders & Invoicing: place, pay, invoice, list, get |
| `examples/keel-example-minimal` | `keel-example-minimal` | Kelson golden path: host boot -> module registration -> engine execution -> delta stone |
| `examples/keel-example-reference` | `keel-example-reference` | Kelson reference application (S6): appointments domain end-to-end — manifest graph, policy-gated execution, delta+outbox, search, MCP tools |
| `examples/keel-host-demo` | `keel-host-demo` | Kelson API host: boots the ApplicationHost, serves health/readiness and the first routes |
| `examples/keel-host-worker` | `keel-host-worker` | Kelson worker host: durable job runner (claim loop, handlers, outbox pump) |
| `examples/multi-tenant-saas` | `multi-tenant-saas` | Kelson Multi-Tenant SaaS Reference Application: Clinic Management System |
