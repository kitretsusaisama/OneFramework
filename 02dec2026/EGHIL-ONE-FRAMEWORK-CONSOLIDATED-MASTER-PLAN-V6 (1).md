# KELSON — Unified One Framework Enterprise Master Plan

**Canonical document:** Consolidated Master Plan V6.0  
**Date:** 29 November 2026  
**Status:** Proposed target architecture and execution plan; not an implementation acceptance record  
**Source baseline used by prior audits:** Increment 18 / `KELSON-One-Framework-Refactor-18.zip`; all source-specific status must be revalidated against the canonical current Git revision before implementation  
**Public developer surface (proposed):** `kelson` CLI + `keel` framework facade  
**Architecture:** Kernel → Framework / Platform → Application  
**Default topology:** Governed modular monolith; separate processes/services only for justified trust, fault, scale, resource or deployment boundaries

---

## Document purpose

This is the single consolidated KELSON master plan. It brings together the earlier modular-monolith plan, V2 enterprise product specification, V3 no-rebuild/DX research addendum, V4 Kernel–Framework–Application architecture, and V5 Laravel/Next.js-style developer product and distribution plan.

It is organized as one authoritative plan with detailed supporting requirements. It is not a claim that the repository currently implements all described capabilities. Every implementation, test, security, performance, no-rebuild, compatibility and production-readiness statement must be proven against a specific source revision, artifact digest, configuration and execution environment.

## Controlling decisions and precedence

1. **V6 Kernel → Framework → Application is the only controlling top-level layer model.** Kernel is L0, Framework/Platform is L1, Application is L2.
2. The earlier Interface → Application/Domain → Infrastructure/Runtime model is not a competing three-layer architecture. Interface, domain and product-specific adapters are internal concerns of the Application layer; reusable infrastructure and runtime implementations belong to the Framework layer.
3. The product experience follows the Laravel/Next.js pattern: install an independent CLI, generate an independent project, depend on one primary public facade, use project-aware development/build commands, and deploy the generated application independently.
4. Cargo remains the Rust dependency resolver and compiler. KELSON may provide module discovery, compatibility checks and workflow orchestration, but must not replace Cargo with a parallel package manager.
5. The modular monolith remains the default. Three logical layers do not mean three services, processes, binaries or giant crates.
6. The D0–D3 no-rebuild model is retained. The classifier is advisory, not an authority. Native D3 changes require a normal build/release path.
7. The V4 W0–W16 roadmap is the controlling technical sequencing. V5 DX0–DX9 milestones are mapped into it in the consolidated execution section below.
8. Detailed V2 requirements and V3 runtime/no-rebuild requirements are retained as supporting specifications. If they conflict with the V6 controlling architecture or a ratified ADR/KF/RF/security contract, the controlling ratified record wins until formally amended.
9. `kelson`, `keel`, command names, feature names, installer channels and package names are proposed product interfaces until reserved, implemented, published and qualified. Illustrative commands are not claims that commands already exist.
10. No “1000x”, “production-ready”, “zero downtime”, “no rebuild” or standards-conformance claim is accepted without defined measurements and evidence.

## How to read this plan

| Part | Role | Authority |
|---|---|---|
| Part I | Controlling Kernel / Framework / Application architecture and core implementation plan | Primary architecture authority |
| Part II | Laravel/Next.js-style developer product, distribution, CLI, templates, packaging and adoption | Controlling detailed DX/distribution specification; refines Part I |
| Part III | Detailed V2 product capabilities, application behavior, data, security, reliability, testing and enterprise appendices | Supporting requirements; layer terminology reinterpreted under Part I |
| Part IV | V3 no-rebuild, runtime generation, performance, security and qualification details | Supporting technical specification; V6 layer model controls |
| Part V | Consolidated execution programme, acceptance gates, hard decisions and release criteria | Controlling execution and qualification plan |

## Product outcome

KELSON must become one framework product on which independent developers and enterprises can build sophisticated software without understanding its internal crate topology. A normal developer should be able to:

```bash
# Install KELSON CLI from an official signed distribution
kelson new acme-platform --profile saas
cd acme-platform
kelson doctor
kelson dev
kelson check
kelson test
kelson build
kelson package
kelson start
```

These are target command contracts. The real product underneath is Rust-native, modular, typed, secure-by-default, independently deployable and capable of controlled no-rebuild evolution for explicitly supported runtime artifacts.

KELSON succeeds when it measurably reduces application boilerplate, time-to-first-working-application, repeated infrastructure work, integration risk and operational ambiguity—without hiding security, data, failure or lifecycle behavior behind magic.

---

## Master table of contents

1. Controlling architecture: Kernel / Framework / Application
2. Kernel, framework and application ownership and dependency rules
3. Developer product: Laravel/Next.js-style workflow
4. Distribution channels and artifact trust
5. Application blueprints, facade, packages and module ecosystem
6. No-rebuild runtime: D0–D3, signed artifacts and generations
7. Identity, authorization, multi-tenancy and zero trust
8. Persistence, transactions, events, jobs, workflows and scheduling
9. API, configuration, integration and client boundaries
10. Security engineering, observability, reliability and performance
11. SDLC, governance, compatibility, upgrades and enterprise operations
12. Reference application portfolio and qualification dossier
13. Consolidated W0–W16 execution roadmap and DX crosswalk
14. Acceptance gates, failure modes, risks and production release decision
15. Detailed retained requirements and technical appendices

---


# Part I — Controlling architecture: Kernel / Framework / Application

# V4 Controlling Architecture — Kernel / Framework / Application

**Decision status:** Proposed architecture decision; ratification required.  
**Authority:** This section controls the target layer model for this master plan. It does not silently amend an already-ratified ADR, KF/RF acceptance record, package ownership record or security policy. Where a ratified source conflicts, record the conflict and resolve it through an ADR before implementation.

## V4.0 Executive decision

KELSON shall expose **three top-level architecture layers**:

1. **Kernel** — the smallest stable trusted foundation and contract substrate.
2. **Framework / Platform** — the reusable enterprise capability and runtime layer built on the kernel.
3. **Application** — the product-specific software built on the framework.

This is the authoritative three-layer model. The V3 terms “Interface / Experience”, “Application / Domain” and “Infrastructure / Runtime” remain useful *internal application concerns*, but they are no longer the three top-level KELSON layers. In V4, interface, domain and product-specific application adapters all belong to Layer 2: Application. Reusable HTTP, database, identity, authorization, workflow, storage and runtime implementations belong to Layer 1: Framework / Platform. The kernel is a separate Layer 0 beneath them.

```text
┌──────────────────────────────────────────────────────────────────────┐
│ LAYER 2 — APPLICATION                                                 │
│ Product UI / routes / APIs / domain / use cases / workflows / modules │
│ Product policies / product-specific adapters / application tests     │
└───────────────────────────────────┬──────────────────────────────────┘
                                    │ stable public keel API / SDK
                                    ▼
┌──────────────────────────────────────────────────────────────────────┐
│ LAYER 1 — FRAMEWORK / PLATFORM                                        │
│ Composition / application host / execution / data / identity / auth   │
│ tenancy / HTTP / jobs / events / workflows / WASM / no-rebuild        │
│ adapters / control integration / release integration / observability │
│ CLI / generators / testkit / migrations / diagnostics / operations   │
└───────────────────────────────────┬──────────────────────────────────┘
                                    │ kernel contracts and primitives
                                    ▼
┌──────────────────────────────────────────────────────────────────────┐
│ LAYER 0 — KERNEL                                                      │
│ Stable IDs / errors / time and deadlines / cancellation / digests     │
│ lifecycle primitives / resource-budget values / version primitives   │
│ minimal typed contracts / invariant helpers / safe foundational APIs │
└──────────────────────────────────────────────────────────────────────┘

Separate trust authorities (not extra application layers):
  Control authority | Serving execution | Build/signing authority | Governance
```

The three layers are logical ownership and dependency boundaries. They are **not** three mandatory services, processes, binaries or giant Cargo crates. KELSON remains a modular monolith by default. Runtime distribution is introduced only where a measurable trust, availability, scaling, resource or deployment boundary requires it.

## V4.0.1 Product promise

A product team should be able to build a serious enterprise application by depending on one public KELSON facade (`keel`), following one generated application structure, and using stable framework capabilities. It should not need to know the internal crate graph, hand-wire dozens of providers, or reimplement security, lifecycle, persistence, background execution, telemetry and release conventions.

A platform team should be able to govern the kernel and framework independently from application release cadence, qualify adapters and extensions, enforce policy in CI, and upgrade applications through explicit compatibility contracts.

A security/SRE team should be able to determine which authority admitted an operation, which principal and tenant context it used, which policy and runtime generation were active, which artifact was executed, what durable side effects occurred, and how the system recovers after a crash or partition.

## V4.0.2 Non-negotiable architectural invariants

- Kernel is small, dependency-light, deterministic where practical, and has no product-specific business rules.
- Framework depends on kernel; applications depend on the public framework surface. Application code must not depend on private framework internals.
- Framework implementations may use internal ports and adapters; domain/application code must not import concrete vendor drivers.
- No layer may create authority merely by constructing a struct, parsing a header, reading a tenant ID or declaring a capability in a manifest.
- A declared capability is a request; a verified, scoped, revocable grant is authority.
- No-rebuild activation is a framework/runtime capability governed by signed artifacts, compatibility, policy, generation identity and evidence; it is not a kernel feature and not an application-side dynamic linker.
- Immutable runtime generations are the unit of activation and rollback. Never mutate an active generation in place.
- Build, sign, control and serving authority remain separated. The serving process cannot mint release signatures or grant itself new capabilities.
- In-process typed calls are the default within a trusted monolith. Network calls are reserved for genuine trust/deployment boundaries.
- One public facade is the normal application dependency. Advanced escape hatches must be explicit, documented, versioned and testable.
- No production readiness claim without evidence tied to exact source revision, build, configuration, target and environment.

## V4.1 Layer 0 — Kernel: detailed architecture contract

### V4.1.1 Mission and threat model

The kernel is the smallest foundational substrate whose correctness is assumed by higher layers. It is part of the trusted computing base (TCB). A defect in a kernel invariant can affect every application and framework capability; therefore kernel scope must be deliberately narrow and its change process stricter than ordinary feature development.

The kernel is not a miniature operating system, not a general-purpose service container, not a place to put every shared type, and not a dumping ground for abstractions that happen to be used by two crates.

### V4.1.2 Kernel owns

| Capability family | Kernel responsibility | Explicit limit |
|---|---|---|
| Stable identifiers | Strongly typed opaque IDs, validated representation, canonical formatting | Does not decide who owns or may use an ID |
| Error foundation | Stable error categories/codes, safe context representation, source-independent classification | Does not own HTTP status mapping, retry policy or user-facing copy |
| Time and deadlines | Clock/deadline value contracts, monotonic-time semantics, deadline propagation primitives | Does not run timers, schedulers or distributed clock authority |
| Cancellation | Cancellation token/contract and cooperative cancellation semantics | Does not supervise jobs or decide business cancellation |
| Lifecycle primitives | Small state/transition vocabulary and transition validation helpers | Does not boot the application host or coordinate fleet activation |
| Resource budgets | Typed limits/budget values and accounting contracts | Does not own process/container quotas or provider-specific enforcement |
| Digests/version primitives | Canonical digest and semantic/revision identity types where required by contracts | Does not own artifact registry, signing keys, trust roots or release publication |
| Context primitives | Typed correlation/operation identifiers and minimal context envelope | Does not treat caller-supplied metadata as authenticated identity |
| Capability references | Opaque capability identifiers and request/decision vocabulary | Does not issue grants, authorize access or expose ambient authority |
| Contract primitives | Small stable traits/value types needed to connect framework subsystems | Must not absorb full application services or provider implementations |

Kernel APIs must be boring, predictable, low-allocation on hot paths where practical, and straightforward to reason about. Public kernel contracts should be few, stable and exhaustively documented.

### V4.1.3 Kernel must not own

- HTTP servers, routers, controllers, templates, UI, RPC transports or serialization frameworks as mandatory dependencies.
- PostgreSQL/MySQL drivers, SQLx pools, Redis clients, message brokers, object-storage clients or cloud SDKs.
- Business entities such as Order, Patient, Invoice, Subscription or Clinic.
- Application aggregates, repository implementations, business workflows or domain policies.
- Authentication protocol flows, password hashing, OAuth/OIDC providers, session stores, MFA or identity federation.
- Authorization policy engines, tenant-resolution policy, grant issuance, approval workflows or privileged elevation decisions.
- WASM engines, module registries, artifact downloads, extension manifests, runtime activation orchestration or plugin lifecycle managers.
- Application host, DI container, service locator, route registry, job scheduler, worker supervisor or deployment controller.
- Control-plane persistence, fleet membership, rollout coordination, signing service, KMS/HSM integration or supply-chain pipeline.
- Product-specific telemetry exporters, logging backends or operational dashboards.

The kernel may define a small type or contract needed by these systems, but it must not own their policy or operational implementation.

### V4.1.4 Kernel dependency policy

Target kernel dependency policy:

- Prefer Rust `core` and `alloc`-compatible implementation for foundational primitives where it is useful and does not distort design.
- Keep platform-specific I/O and async runtime dependencies out of the kernel.
- Avoid requiring Tokio, Axum, SQLx, Wasmtime, OpenTelemetry SDKs, cloud SDKs or database drivers.
- Minimize serialization and cryptography dependencies. A dependency is allowed only when the contract requires it, its version/security lifecycle is owned, and its feature impact is measured.
- Avoid blanket `serde` derives on authority-bearing or secret-bearing types. Serialization must be explicit and purpose-specific.
- No hidden global mutable state, process-global registries or implicit thread-local security context.
- No unsafe code by default. Any exception requires a narrow audited module, explicit safety contract, tests and owner approval.

The current `crates/kernel/Cargo.toml` includes `serde`, `serde_json`, `thiserror`, `time`, `uuid` and `sha2`. V4 does not automatically declare these wrong; it requires a dependency-by-dependency justification and a review of whether `serde_json` and full serialization belong in the trusted substrate. The current crate also contains domain, extension, infrastructure, data and agent modules. Those are migration candidates for review, not permission to move code blindly.

### V4.1.5 Kernel public API and compatibility rules

- Kernel public API changes require an ADR or approved change record, impact analysis, migration guide and compatibility tests.
- Avoid exposing concrete implementation types where opaque newtypes or sealed contracts are sufficient.
- No Rust-native ABI promise across independently compiled modules. Rust's default ABI has no stability guarantee; dynamic extension boundaries must use a deliberately versioned stable interface such as the selected Component Model/WIT contract or a carefully designed C ABI with explicit ownership and version rules.
- Kernel serialization formats, if any, must be versioned independently from Rust type layout.
- No panics for expected invalid input, missing configuration or ordinary external failures; use typed results. Panic containment is required at untrusted plugin/FFI boundaries.
- No application or adapter can bypass kernel invariants by implementing a public trait with weaker semantics.

### V4.1.6 Current kernel source review — migration disposition

The Increment 18 `crates/kernel` contains these conceptual groups: agent delegation; cancellation; clock; data classification/contracts/errors/identity/query/schema; deadlines; canonical/content digests; domain aggregates/entities/events/specifications/value objects; error classification/codes/context; extension capabilities/errors/identity/manifests; identity IDs/principal; infrastructure capability/error/identity/placement; lifecycle ownership/resource envelope/state/transition; limits/budgets/resources; and version/revision/semantic types.

This is a useful foundation, but it is broader than the proposed minimal TCB. The following is the target disposition for a reviewed migration; it is not an instruction to delete or move files before dependency analysis:

| Existing kernel area | V4 target | Reason / action |
|---|---|---|
| `identity/*_id` | Kernel, subject to type/API review | Stable identifiers are foundational; distinguish ID from authenticated identity |
| `identity/principal.rs` | Split: principal reference/value in kernel only if truly inert; verification and trusted principal in Framework Security | A principal-shaped value must not imply verified identity |
| `error/*` | Kernel core + framework-specific mapping | Stable categories can be foundational; HTTP/provider mapping belongs above |
| `clock`, `deadline`, `cancellation` | Kernel contracts/primitives | Keep provider/timer orchestration out |
| `lifecycle/state`, `transition` | Kernel only if generic and policy-free | Host lifecycle and distributed activation remain Framework Runtime/Control |
| `lifecycle/ownership`, `resource_envelope` | Split by meaning | Generic resource values may remain; process/resource ownership policy belongs to runtime |
| `limits/*` | Kernel value types; enforcement in Framework | A limit declaration is not enforcement |
| `digest/*` | Kernel identity types or Framework integrity service | Signing, key custody, provenance and trust verification stay above |
| `version/*` | Kernel semantic primitives | Module/app compatibility policy belongs to Framework |
| `domain/*` | Framework domain toolkit or Application | Generic DDD helpers are optional framework capabilities, not TCB primitives |
| `data/*` | Framework data contracts | Schema/query/data access policy and provider behavior are above kernel |
| `extension/*` | Framework module/extension subsystem | Manifest admission, capability negotiation and activation are framework policy |
| `infra/*` | Framework infrastructure/control contracts | Placement and provider capability policy are not kernel primitives |
| `agent/*` | Framework agent subsystem or optional extension | Delegation semantics are product capability and security policy |

Before moving any module: generate reverse-dependency inventory, public API inventory, serialization compatibility report, feature graph, tests, and KF/RF traceability; preserve old import paths only through a deliberate deprecation window if they were published.

### V4.1.7 Kernel qualification gates

- Property tests for ID canonicalization, deadline ordering, cancellation monotonicity, state transition legality and digest canonicalization.
- Fuzz parsers and deserializers that remain in kernel.
- Miri for unsafe code if any; sanitizer and cross-target checks where supported.
- Compile-fail tests for invalid type combinations and forbidden construction paths.
- API compatibility check for every public release.
- Dependency audit, license audit, feature-size audit and reproducible build check.
- No network/database/OS integration tests in the kernel suite; those belong to framework adapters and system qualification.
- A kernel change must trigger a complete downstream conformance suite because it has broad blast radius.

## V4.2 Layer 1 — Framework / Platform: complete enterprise capability plane

### V4.2.1 Mission

The framework layer turns kernel primitives into complete, composable, secure and observable capabilities. It is the main engineering surface maintained by the KELSON team. It owns operational implementations, provider lifecycle, composition and policy enforcement mechanisms.

Framework is not one monolithic service object. It is a set of capability domains with explicit owners and contracts, presented through one curated facade.

### V4.2.2 Framework capability domains

| Domain | Responsibilities | Required contracts and failure semantics |
|---|---|---|
| Application host | Boot, configuration, composition, readiness, drain, shutdown | Deterministic startup order; fail-fast required dependencies; bounded shutdown |
| Composition / DI | Typed dependency graph, scopes, provider resolution, graph validation | No ambiguous bindings; no hidden service locator; cycle diagnostics; deterministic graph |
| Execution engine | Commands, queries, operation envelopes, middleware/interceptors | Deadline/cancellation, policy admission, typed outcomes, bounded concurrency |
| HTTP / API | Routing, middleware, OpenAPI, request limits, response mapping | Strict validation, body limits, request deadlines, safe errors, rate limits |
| Identity | Authentication integrations, credential lifecycle, sessions, federation | Verified identity evidence, rotation/revocation, replay protection, secure session lifecycle |
| Authorization | RBAC/ABAC/relationship policies, decision cache, policy versioning | Default deny, explicit subject/action/resource/context, explainable audit decision |
| Tenancy / ownership | Tenant selection, hierarchy, tenant-owned resources, isolation context | Tenant is not trusted from request alone; tenant context bound to verified authorization |
| Data access | Models, repositories, query builder, unit of work, transactions, migrations | Provider-specific semantics explicit; transaction guarantees tested on each DB |
| Eventing | Domain/integration events, outbox/inbox, delivery and replay | At-least-once delivery expected; idempotent effects; ordering scope explicit |
| Jobs / workflows | Durable jobs, state machines, scheduler, saga/compensation | Leases, fencing, dedupe, durable checkpoints, misfire semantics, crash recovery |
| Cache / storage / search | Cache, object storage, search, file lifecycle | Tenant-aware keys, bounded TTL, consistency contract, data classification and deletion |
| Integration adapters | Email, payment, identity provider, external APIs, brokers | Timeouts, retries with jitter, circuit breaking, idempotency, secret isolation |
| Modules / WASM | Manifest validation, ABI, sandbox, capability grants, module lifecycle | Signed immutable artifact, least authority, resource limits, revocation and compatibility |
| No-rebuild runtime | D0-D2 change planning, artifact verification, generation prepare/commit/drain | Immutable generations, signed artifacts, exact digest binding, rollback and fleet reconciliation |
| Control integration | Desired state, node registration, activation, fencing, rollout | Separate authority from serving; durable state and stale leader rejection |
| Release / supply chain | Build, SBOM, provenance, signing, channels, upgrades | Immutable artifacts, attestation verification, key separation, rollback policy |
| Observability | Logs, metrics, traces, audit, profiling, diagnostics | Correlation without trust confusion; cardinality budgets; secret redaction |
| CLI / developer tooling | `kelson new`, dev, test, check, explain, package, deploy, doctor | Commands invoke real workflows; deterministic machine-readable output and actionable diagnostics |
| Testkit / conformance | Fakes, fixtures, contract suites, chaos harnesses | Fakes never replace required real-provider qualification |

### V4.2.3 Framework internal architecture

Use a hexagonal / ports-and-adapters architecture inside capability domains:

```text
Public facade (`keel`)
       |
Application host + composition root
       |
Capability APIs (identity, data, jobs, workflow, HTTP, modules...)
       |
Owned ports / contracts / policy interfaces
       |
Provider adapters (PostgreSQL, MySQL, Redis, broker, cloud, etc.)
```

The public facade is a curated API, not a dependency aggregator that exposes every internal type. Framework modules may depend on kernel and on approved lower-level contracts. They must not form cycles. Cross-domain calls inside one process should be typed and direct where possible; do not insert a broker or HTTP hop merely to make the diagram look distributed.

### V4.2.4 Framework module contract

Every capability module must define:

- stable module ID and owner;
- purpose and explicit non-goals;
- public API surface and visibility;
- dependency allowlist and forbidden dependency set;
- lifecycle and readiness contract;
- configuration schema, secret references and validation;
- authority requirements and capability grants;
- resource budget and concurrency model;
- data ownership, migrations and transaction semantics;
- error taxonomy, retry/idempotency behavior;
- telemetry, audit and redaction requirements;
- compatibility policy and deprecation schedule;
- unit, contract, integration, adversarial, recovery and performance tests;
- documentation, example, runbook and evidence record.

A module is not complete merely because it exports a trait or is listed in a registry.

### V4.2.5 Public facade and feature model

- Default application dependency: one `keel` package.
- Feature profiles: `minimal`, `web`, `data-postgres`, `data-mysql`, `enterprise`, `wasm`, `agents` or equivalent only after feature graph review.
- Feature combinations must not silently pull mutually incompatible providers or accidentally unify privileged features.
- Application-visible feature names must be stable and documented; internal crate names remain private.
- Optional integrations must be truly optional at compile time and runtime.
- Compile-time feature selection and runtime activation are distinct: a feature not compiled into the host cannot be conjured by a D0 runtime flag.
- Provide `keel::prelude` conservatively; avoid a prelude that hides authority-bearing APIs or imports every capability.
- Provide a public API registry and out-of-tree consumer compile fixtures for each supported profile.

Cargo feature unification and resolver behavior must be tested as part of the supported workspace and consumer build model; the workspace resolver alone does not guarantee that separate application feature profiles are isolated. See the Cargo resolver documentation in the research references.

## V4.3 Layer 2 — Application: how enterprises build software on KELSON

### V4.3.1 Mission

The application layer contains product intent: user journeys, APIs, domain invariants, business policies, product-specific workflows, UI and application-owned adapters. It consumes the framework; it does not implement a competing framework.

### V4.3.2 Canonical application structure

```text
enterprise-product/
  Cargo.toml                  # one normal dependency: keel
  keel.toml                   # product identity and selected profile
  application.toml            # module composition and runtime declarations
  src/
    main.rs                   # boot only
    interface/                # HTTP/API/CLI/webhook/UI boundary
    modules/
      customers/
        domain/                # entities, value objects, invariants
        application/           # commands, queries, use cases
        ports/                 # product-owned interfaces
        interface/             # module API/route bindings
      orders/
        domain/
        application/
        ports/
        interface/
    policies/                  # product-specific policy definitions
    workflows/                 # business workflow definitions
    adapters/                  # product-specific adapters implementing ports
  config/
    base.toml
    development.toml
    production.toml
  migrations/
  modules/                     # separately packaged extension modules when needed
  tests/
    unit/
    integration/
    contract/
    adversarial/
    recovery/
    e2e/
  docs/
    architecture/
    decisions/
    runbooks/
  .kelson/
    lock.json                  # immutable resolved module/provider digests; no secrets
```

The generator must create the smallest useful structure. Do not generate empty modules, speculative traits, unused adapters or a dozen folders for a hello-world application. An enterprise profile can add bounded contexts, worker roles, outbox/inbox, policy packs and deployment overlays.

### V4.3.3 Application internal dependency rules

- Interface calls application use cases; it does not call repositories directly.
- Application use cases coordinate domain objects and ports; they do not contain transport parsing or vendor SQL.
- Domain code owns invariants and has no dependency on KELSON runtime internals, HTTP, database drivers or cloud SDKs.
- Application-owned ports express product-specific needs. Framework-owned ports express reusable infrastructure contracts. Do not create duplicate abstractions for the same concept.
- Product-specific adapter implementations live in the application repository when they are unique to that product; reusable adapters belong to the framework repository.
- A business operation must declare authorization intent, transaction boundary, idempotency semantics and side-effect strategy.
- Application code must not manually manipulate runtime-generation pointers, signing keys, fleet fences or control-plane records.

### V4.3.4 Developer golden path

The supported experience should be:

```text
kelson new orders --profile enterprise-saas
cd orders
kelson dev
kelson doctor
kelson test
kelson check --security --architecture
kelson package --locked
kelson deploy --environment staging
kelson release promote --channel stable
```

These are target command contracts, not a claim that every command exists or works in the current source. Each command must have a stable schema, exit codes, deterministic behavior, human and JSON output, and real end-to-end behavior. The CLI must never report success merely because a feature label or manifest exists.

### V4.3.5 Application templates and reference apps

Maintain a graduated set:

- `minimal`: smallest host and one use case;
- `api-service`: routes, validation, auth and OpenAPI;
- `enterprise-saas`: organization, tenant, roles, audit, billing boundary and data isolation;
- `workflow`: durable workflow, approval, jobs, events and recovery;
- `commerce`: order, inventory, payment adapter, idempotency and outbox;
- `healthcare`: facility hierarchy, sensitive data access, consent and immutable audit;
- `agent-enabled`: tool contracts, policy gate, scoped execution and audit.

Templates are executable reference applications. Every generated template must build from a clean directory using only documented public dependencies and commands.

## V4.4 Cross-layer dependency and ownership rules

### Allowed dependency direction

```text
Application  ───────► Framework public APIs
Application  ───────► Kernel only for explicitly approved foundational types
Framework    ───────► Kernel
Framework    ───────► Framework-owned lower-level contracts
Adapters     ───────► Ports/contracts they implement
Kernel       ───────► no Framework or Application dependency
```

The framework may provide a domain toolkit, but application domain code should not need to depend on runtime internals. An application may use selected kernel primitives directly only when the public facade intentionally re-exports or documents them; otherwise prefer the framework API to prevent coupling to low-level types.

### Forbidden edges

- Kernel -> Framework, Application, DB, network, runtime host or vendor SDK.
- Domain -> HTTP, SQLx, Redis, cloud provider, Wasmtime or control-plane implementation.
- Application -> private `platform/keel-*` crates in normal builds.
- Serving runtime -> signing private key or build-system authority.
- Plugin -> host memory, host filesystem, secrets or network except through explicit grants and mediated imports.
- Control plane -> direct unmediated mutation of serving process memory.
- One framework capability -> another capability's private storage schema without a supported contract.

### Three graphs must remain separate

1. **Source dependency graph:** crate/package imports and build features.
2. **Application composition graph:** modules, providers, routes, operations and dependencies for one app.
3. **Runtime authority/evidence graph:** principals, grants, tenants, generations, artifacts, nodes, activation, fences and evidence.

A source dependency is not a runtime grant. A manifest dependency is not proof that a module is trusted. A runtime capability is not a Cargo dependency.

## V4.5 No-rebuild as a first-class Framework capability

### V4.5.1 Preserve the existing D0–D3 model

| Class | Change type | Expected path | Host rebuild? | Main controls |
|---|---|---|---|---|
| D0 | Data/config/flags/route manifests/tenant overlays within precompiled capability | Validated config or data snapshot publication | No, within declared schema/feature bounds | Schema validation, policy, tenant scope, versioning, atomic snapshot |
| D1 | Constrained policies, decision tables, workflow definitions | Compile/validate into a bounded execution plan | No, if interpreter and operation set already exist | Typed DSL, deterministic evaluation, limits, approvals, compatibility |
| D2 | Signed sandboxed WASM/component modules | Fetch, verify, instantiate, prepare and activate new generation | No host rebuild; process restart may still be required by profile | Signature/provenance, ABI/WIT, capability grants, resource quotas, generation protocol |
| D3 | Native Rust or host binary changes | Normal build, test, sign and rollout | Yes | CI, provenance, release, compatibility, rollback |

The development-loop classifier is a planner/advisor, not a security authority. It cannot downgrade a change to D0/D1 merely because that is faster. Classification is based on the actual semantic diff and affected capability contract. Ambiguous or mixed changes take the more restrictive class.

### V4.5.2 End-to-end D0/D1/D2 activation protocol

1. Developer edits a supported artifact or policy.
2. CLI computes semantic change set and affected dependency/contract closure.
3. Planner classifies D0/D1/D2/D3 and emits a reasoned impact report.
4. Static schema/DSL/ABI checks run; unsupported operations fail closed.
5. Build service produces immutable content-addressed artifact where applicable.
6. Provenance and SBOM bind source, builder, dependencies, toolchain and artifact digest.
7. Signing authority signs the artifact/metadata according to role policy; application host cannot self-sign.
8. Registry stores immutable artifact and versioned metadata; no mutable `latest` as identity.
9. Control authority creates a durable activation intent with expected current generation, target generation, artifact digest, policy version, rollout scope and fencing epoch.
10. Each serving node fetches exact content, verifies digest, signature, trust root, revocation, ABI, schema, compatibility and resource profile.
11. Node materializes the candidate without exposing it to new requests.
12. Candidate receives readiness probes pinned to its exact generation and required dependency set.
13. Authority commits activation using compare-and-swap against the expected prior generation and fence.
14. Serving nodes publish the immutable candidate through a sealed serving handle and acknowledge exact generation/artifact/node-incarnation/fence identity.
15. Admission opens only after the local serving pointer, readiness token and authoritative activation head agree.
16. Existing requests/jobs remain pinned to the generation they started with, subject to bounded drain policy.
17. Rollback creates a new activation to a prior known-good immutable artifact; it does not mutate history or decrement a fence.
18. Fleet convergence is measured from durable per-node acknowledgements; no node is assumed updated because a controller sent a message.

### V4.5.3 No-rebuild guarantees must be separately stated

- `NO_HOST_REBUILD`: host executable digest unchanged.
- `NO_PROCESS_RESTART`: process incarnation unchanged.
- `NO_REQUEST_DOWNTIME`: service meets an explicitly measured availability/latency criterion during cutover.
- `FLEET_CONVERGED`: all required eligible nodes acknowledge the exact target generation.

These are independent outcomes. A release must state which were proven. Never use “zero downtime” as a synonym for “no rebuild”.

### V4.5.4 Immutable generation and fencing requirements

Generation identity must bind at minimum: application ID, generation ID, manifest digest, executable bundle digest, module set and digests, ABI/WIT versions, policy/config snapshot digests, schema compatibility range, signer/provenance identity, creation/expiry metadata and activation ID.

The serving process pins one generation for the complete operation/request/job execution. A pointer swap cannot change the dependencies visible to an in-flight operation. Generation resources are reclaimed only after all leases/references drain or expire under an explicit recovery policy.

Distributed activation uses durable compare-and-swap and monotonically increasing fencing epochs. Every durable mutation checks the current fence. Local mutexes, process-local maps, Redis-only locks or controller leadership alone are insufficient as the source of truth.

### V4.5.5 WASM/component safety

- Use a versioned portable component contract; do not rely on Rust ABI stability for independently built plugins.
- Define WIT packages and compatibility rules; avoid passing host pointers, Rust trait objects or opaque memory references across the boundary.
- All imports are mediated and capability-scoped. No ambient filesystem, network, environment, clock, randomness or secret access.
- Enforce memory/table/instance/component-handle limits, fuel or equivalent deterministic work budget where appropriate, epoch interruption for bounded cancellation, wall-clock deadlines, output-size limits and host-call budgets.
- A WASM sandbox is not a complete security boundary if host functions expose unsafe capabilities or resource exhaustion is unbounded.
- Separate compile/validation from serving activation. Precompile/cache by content digest and runtime compatibility; bound cache size and eviction.
- Test malicious modules: infinite loops, memory growth, handle exhaustion, oversized output, reentrancy, trap storms, host-call floods, malformed component metadata and capability confusion.

### V4.5.6 Schema and data compatibility

No-rebuild application code must not activate against incompatible persistent data. Use expand-migrate-contract patterns:

- Expand schema with backward-compatible nullable/defaulted additions.
- Deploy code capable of reading old and new shapes.
- Backfill with bounded, resumable, observable jobs.
- Verify data invariants and compare counts/checksums.
- Shift reads/writes under an explicit compatibility window.
- Remove old schema only after all old generations and rollback windows have expired.

Database schema migration is not automatically a D0 config change. Destructive schema changes are release operations and require backup/restore and rollback analysis.

## V4.6 Security and authority architecture

### V4.6.1 Authority chain

```text
Credential / external identity proof
       ↓ verification
Verified principal (Framework Security authority)
       ↓ policy evaluation with action/resource/context
Authorization decision + scoped grant (where needed)
       ↓ operation admission
Execution context bound to tenant, operation, generation and deadline
       ↓ mediated side effect
Durable audit / evidence
```

A user ID, email, JWT decode, tenant header, module manifest permission or caller-constructed `Principal` is not by itself proof of identity or authorization.

### V4.6.2 Identity and authorization

- Authentication establishes a verified principal through an approved trust provider.
- Authorization is evaluated for subject, action, resource, tenant, relationship, environment, policy version and risk context.
- Tenant selection is not tenant authorization.
- Roles are one policy input, not the whole authorization model.
- Delegation is explicit, attenuable, time-bounded, audience-bound and revocable.
- Service identities and workload identities are distinct from human users.
- Step-up authentication is required for high-risk operations according to policy.
- Session rotation, refresh token rotation/reuse detection, CSRF protections, secure cookies, replay defense and revocation are framework responsibilities.
- OAuth/OIDC implementation must align with current IETF security BCP; browser-based clients must be evaluated against the applicable browser-app guidance.

### V4.6.3 Tenant isolation

Tenant scope must propagate through every path: HTTP, GraphQL/RPC, background jobs, workflows, events, cache, search, files, object storage, audit, exports, analytics, AI retrieval and admin tools.

- No implicit global tenant fallback.
- Every operation declares whether it is tenant-scoped, platform-scoped or explicitly cross-tenant administrative.
- Cross-tenant operations require a distinct privileged authority, reason, approval where required, short duration and audit evidence.
- Database RLS is defense in depth, not a substitute for application authorization. PostgreSQL table owners and privileged roles can bypass normal RLS behavior; tests must use realistic non-owner application roles and verify backup/admin paths separately.
- PostgreSQL and MySQL must have independent isolation designs and qualification suites. Do not claim parity by implementing a shared trait alone.
- Cache keys, unique constraints, foreign keys, object paths, search filters and event routing must include tenant identity where applicable.

### V4.6.4 Control, serving and supply-chain separation

- **Control authority:** approves desired state, activation, policy publication, fleet membership and fences.
- **Serving plane:** verifies and executes only admitted artifacts under bounded grants; cannot mint grants or sign releases.
- **Build authority:** builds artifacts in isolated environments and emits provenance/SBOM.
- **Signing authority:** signs only approved immutable digests; keys held by a dedicated protected service/HSM/KMS according to threat model.
- **Governance authority:** approves package ownership, architecture exceptions and risk acceptance; its audit records are durable.

A single operator CLI can orchestrate these systems, but it must not collapse their privileges into one credential.

## V4.7 Data architecture and persistence

### V4.7.1 Data ownership

Each bounded context owns its schema/table write model and migration lifecycle. Shared read models are explicit projections; cross-context direct writes are forbidden except for a documented atomic transaction boundary owned by one use case.

### V4.7.2 Transaction contract

Define and test:

- unit-of-work boundary;
- isolation level and locking expectations;
- optimistic concurrency/version checks;
- idempotency key scope and retention;
- transactional outbox append;
- inbox deduplication and aggregate ordering;
- retry and uncertain-commit reconciliation;
- external side-effect idempotency;
- dead-letter and replay policy;
- schema migration compatibility.

Do not promise exactly-once delivery across external systems. Promise at-least-once transport plus idempotent business effects where the receiver supports it, with reconciliation where it does not.

### V4.7.3 Database provider qualification

PostgreSQL is the reference qualification target initially. MySQL is a separate supported provider only after its own transaction, locking, DDL, JSON, index, collation, isolation, RLS-equivalent tenant defense, migration and failure semantics are tested. Unsupported semantics must be explicit capabilities, not silently emulated.

For each provider run: migration from empty, upgrade from every supported prior schema, rollback/forward-recovery, concurrent writes, lock contention, deadlock retry, failover/connection loss, uncertain commit, pool exhaustion, tenant isolation, backup/restore and data consistency verification.

## V4.8 Performance and efficiency architecture

Performance is a measured contract, not an adjective. Do not hardcode targets from a developer laptop or compare warm in-process microbenchmarks to production network paths.

### V4.8.1 Hot path design

- Compile and validate composition graphs at boot or artifact preparation; do not repeatedly resolve the full graph per request.
- Prefer static dispatch and typed in-process calls for stable hot paths; use dynamic dispatch at explicit extension/provider seams.
- Avoid per-request cloning of large context maps; use immutable/shared snapshots with bounded lifetime.
- Use structured bounded telemetry and asynchronous export; never block request execution on telemetry backend availability.
- Keep lock scope narrow; avoid global registry locks in request paths.
- Apply backpressure before unbounded queues or memory growth.
- Pool database and network resources with explicit concurrency and queue budgets.
- Cache only when invalidation and tenant scoping are defined.
- Precompile/validate WASM artifacts and cache by immutable digest.
- Avoid reflection-heavy runtime magic and unbounded plugin discovery on hot paths.

### V4.8.2 Benchmark suite

Measure cold start, warm startup, p50/p95/p99/p99.9 latency, throughput, CPU/request, allocations/request, peak RSS, context-switching, DB pool wait, queue wait, cache hit/miss, module dispatch overhead, WASM host-call overhead, generation swap pause, drain time, recovery time and telemetry overhead.

Profiles: minimal API, authenticated API, tenant-authorized DB read/write, transaction + outbox, job enqueue/claim/complete, workflow step, D0 config swap, D1 policy activation, D2 WASM module activation, 1/10/100 tenant skew, 1/10/100 module count, cold cache and overload.

### V4.8.3 Performance acceptance

Set numeric budgets only after baseline measurement on pinned hardware/CI and a documented production-like environment. Require regression thresholds per workload, confidence intervals, repeated runs, flamegraph/profile artifact, workload generator version and environment manifest. No single average-latency number is enough.

## V4.9 Developer experience and enterprise adoption

- One front door: `kelson` CLI and `keel` Rust facade.
- One canonical app generator with progressive profiles.
- One predictable config hierarchy with schema validation and safe secret references.
- One error model with stable codes, remediation, source location and machine-readable diagnostics.
- One testkit that supports unit, contract, integration, tenant isolation, fault injection and generation pinning.
- One migration workflow that previews, locks, applies, verifies and records results.
- One local developer environment that is reproducible and never silently uses production credentials.
- One application health model distinguishing liveness, readiness, startup, dependency health and degraded capability.
- One public API compatibility policy and generated API docs.
- One upgrade assistant that analyzes app lockfiles, module ABI, config schema, database schema and deprecated APIs before changing anything.

The CLI must provide explainable plans (`kelson explain`, `kelson doctor`, `kelson graph`, `kelson diff`, `kelson module inspect`, `kelson runtime status`, `kelson release verify`) and must never hide a dangerous operation behind a friendly command name.

## V4.10 SDLC, governance and supply-chain requirements

Every change follows:

1. Requirement and user outcome.
2. Threat model and architecture impact.
3. Contract and ownership review.
4. Implementation plan and acceptance criteria.
5. Unit/property/contract tests.
6. Real-provider integration tests.
7. Security and tenant isolation tests.
8. Crash/recovery/fault tests where applicable.
9. Performance regression tests for affected hot paths.
10. Documentation and runbook changes.
11. SBOM, provenance and artifact digest.
12. Signature and release approval.
13. Canary/rollout and rollback evidence.
14. Post-release verification and risk closure.

Architecture policy is executable: dependency direction, package ownership, public API, unsafe inventory, feature combinations, migration policy, secret scanning, license policy, artifact provenance and test evidence are CI gates. Heuristic graph findings must be reviewed by an owner and confirmed by compiler/test evidence before they become defects.

## V4.11 Testing and production qualification model

### V4.11.1 Test pyramid and qualification layers

- Kernel: property, compile-fail, fuzz, Miri/unsafe audit, cross-target and API compatibility.
- Framework module: unit, contract, provider integration, lifecycle, concurrency and failure injection.
- Application: domain invariants, use-case tests, API contract, tenant isolation and end-to-end user journeys.
- System: multi-process, real DB, real broker/object storage where supported, network partition, process kill/restart and failover.
- Security: threat-based tests, auth bypass, confused deputy, tenant escape, replay, stale grant, module escape, supply-chain tampering and secret leakage.
- Performance: workload-based latency/throughput/resource profiles and regression gates.
- Operations: backup/restore, disaster recovery, upgrade/rollback, alert/runbook exercises and incident simulations.

### V4.11.2 Evidence record

Every qualification record binds: repository commit, dirty-tree state, artifact digest, toolchain, target, dependency lockfile, feature profile, configuration digest (secret-free), test command, test harness version, environment, fixtures, result, logs, metrics, failure list and reviewer/owner.

Evidence is invalidated by changes to its dependency closure, build inputs or relevant policy unless the qualification system proves the change is non-impacting.

### V4.11.3 Release status vocabulary

Use the existing explicit states: `SOURCE_PRESENT`, `STATIC_PASS`, `UNIT_PASS`, `CONTRACT_PASS`, `INTEGRATION_PASS`, `ADVERSARIAL_PASS`, `RECOVERY_PASS`, `CHAOS_PASS`, `PERFORMANCE_PASS`, `OPERATIONAL_PASS`, `PRODUCTION_QUALIFIED`, `NOT_RUN`, `BLOCKED`, `FAILED`, `RISK_ACCEPTED_WITH_EXPIRY`. Never collapse these into a single green badge.

## V4.12 Repository migration plan — do not flatten the workspace

Increment 18's root workspace already declares nine intended umbrella packages (`kernel`, `runtime`, `platform-services`, `application`, `build`, `control`, `release`, `adapters`, `testkit`), the `framework/keel` facade, many granular `platform/keel-*` packages and explicit excluded consumer/guest/template fixtures. The root workspace uses resolver 2, Rust edition 2021 and `rust-version = 1.92` in the inspected snapshot.

The target is **ownership consolidation and public-surface consolidation**, not immediate source-file consolidation.

### V4.12.1 Target package role mapping

| Existing package/path | V4 target role | Required decision |
|---|---|---|
| `crates/kernel` | Layer 0 | Narrow TCB; audit modules/dependencies; stable contract policy |
| `framework/keel` | Public facade across Layers 1/2 | Sole normal app dependency; API registry and consumer proof |
| `crates/runtime` | Layer 1 runtime umbrella | Canonical owner vs granular runtime crates; no duplicate implementation |
| `crates/platform-services` | Layer 1 capability integration | Explicit capability ownership and dependency DAG |
| `crates/application` | Layer 1 application-host/composition integration, not product code | Clarify name to avoid confusing with Layer 2 apps; rename only via ADR |
| `crates/adapters` | Layer 1 provider adapters | Provider capability matrix and qualification |
| `crates/build` | Build authority | Isolate build workers and provenance generation |
| `crates/control` | Control authority | Separate from serving and signing authority |
| `crates/release` | Release/signing integration | Key custody and release workflow; no private key in serving host |
| `crates/testkit`, `tooling/keel-testkit` | Test/conformance tooling | Resolve overlapping ownership and consolidate API intentionally |
| `platform/keel-core`, `keel-context`, `keel-contracts`, `keel-lifecycle` | Kernel/framework seam | Split primitive contracts from framework orchestration |
| `platform/keel-composition`, `keel-application-host`, `keel-engine`, `keel-command`, `keel-query`, `keel-transaction` | Layer 1 composition/execution | One canonical lifecycle and execution path |
| `platform/keel-identity`, `keel-policies`, `keel-scopes`, `keel-tenancy`, `keel-sessions`, `keel-tokens`, `keel-ownership`, `keel-elevation`, `keel-integrity`, `keel-audit` | Layer 1 security/authority | Define authority ownership and prevent duplicate identity/policy paths |
| `platform/keel-entities`, `keel-repo-*` | Layer 1 data contracts/adapters or sample application | Separate generic data capability from product-specific domain repositories |
| `platform/keel-events`, `keel-jobs`, `keel-scheduler`, `keel-pipeline` | Layer 1 durable execution | Unify state machine, scheduler, leases, outbox/inbox and recovery semantics |
| `platform/keel-wasm`, `keel-registry`, `keel-contract`, `keel-sdk` | Layer 1 extension runtime | Complete signed artifact-to-dispatch path and ABI governance |
| `platform/keel-runtime-control`, `keel-runtime-data-plane`, `keel-deployment` | Layer 1 control/serving integration | Preserve separate authorities and durable activation protocol |
| `platform/keel-http`, `keel-views`, `keel-http-client`, `keel-realtime` | Layer 1 transport capabilities | Keep product routes and UI in Layer 2 |
| `platform/keel-logging`, `keel-metrics`, `keel-tracing`, `keel-telemetry`, `keel-audit` | Layer 1 observability | Clarify operational telemetry vs immutable security audit |
| `tooling/kelson-cli`, `keel-templates`, `keel-console` | Layer 1 developer/operator tooling | One command model; privilege-separated actions |
| `your-app`, `examples/app-*`, templates | Layer 2 | Convert to executable reference applications and out-of-tree fixtures |

This is a provisional mapping from names and source layout. Each package must be reviewed by reading its code, manifest, dependency graph, public API, tests and ADR ownership before reassignment.

### V4.12.2 Migration safety rules

- No mass rename or mass crate merge as the first step.
- No directory deletion based on naming, duplication heuristics or stale reports alone.
- Preserve KF00–KF23 and RF milestone identifiers and evidence links.
- Establish canonical owner for every capability before moving files.
- Move one capability at a time with consumer migration, compatibility shim where required, test parity and rollback path.
- Keep out-of-tree consumer fixtures excluded from workspace if that is part of the proof; test them explicitly through dedicated commands.
- Recompute dependency graph after each wave and compare against approved policy.
- A package is retired only when no supported consumer, build target, fixture, release artifact or documentation reference depends on it.

## V4.13 Master implementation roadmap

The roadmap is dependency-ordered. Parallel work is permitted only where the prerequisite contracts are stable and shared interfaces are ratified.

| Wave | Name | Scope | Exit criteria |
|---|---|---|---|
| W0 | Evidence baseline | Canonical commit/archive digest, toolchain, workspace graph, API inventory, KF/RF state, test environment | Reproducible baseline report; no invented pass states |
| W1 | Architecture ratification | Kernel/framework/application boundaries, ownership, dependency DAG, public surface, authority boundaries | Approved ADRs, package owners, executable architecture policy |
| W2 | Kernel minimization | Audit `crates/kernel`, split primitive vs policy/orchestration modules, reduce deps, stabilize errors/IDs/time/context | Kernel API inventory, no forbidden deps, property/fuzz/compat tests pass |
| W3 | Framework contract consolidation | One host lifecycle, typed composition, execution envelope, module contracts, adapter contract | One end-to-end host path; no duplicate registries/lifecycles |
| W4 | Facade and golden-path DX | `keel` facade, templates, CLI, config, docs, consumer fixtures | Clean app generated and built with one dependency and documented commands |
| W5 | Identity and authorization | Verified principal, sessions, policy, grants, service identity, revocation | Adversarial identity/authorization suite; no caller-created authority |
| W6 | Tenant and data isolation | Tenant hierarchy, PG RLS, MySQL isolation design, repositories, migrations, cache/search/storage isolation | Real provider isolation tests; cross-tenant negative tests pass |
| W7 | Transactional execution | Unit of work, outbox/inbox, dedupe, ordered aggregate, job/workflow state machine, scheduler, saga | Crash/duplicate/uncertain-commit recovery proven on supported DBs |
| W8 | No-rebuild D0/D1 | Semantic classifier, config/policy/workflow plan compile, validation, snapshot publication | Host binary unchanged; correct plan activation and rollback proven |
| W9 | No-rebuild D2 | Signed WASM artifact pipeline, ABI/WIT, sandbox, resource limits, generation prepare/commit/drain | Executable module is dispatched after activation; hostile-module suite passes |
| W10 | Distributed serving and control | Node identity/incarnation, durable ack ledger, fencing, activation reconciliation, fleet convergence | Multi-process stale-controller, crash, partition and failover tests pass |
| W11 | Release and supply chain | SBOM, provenance, signing, TUF-style metadata/update security, channels, rollback | Tamper/rollback/freeze tests and signed release verification pass |
| W12 | Observability and SRE | Correlation, SLOs, health/readiness, alerting, runbooks, backup/restore, DR | Restore/failover/incident exercises meet documented RPO/RTO |
| W13 | Performance qualification | Workload suite, profiles, capacity, resource budgets, regression gates | Reproducible baselines and agreed SLOs met on pinned environment |
| W14 | Enterprise reference apps | SaaS, workflow, commerce, healthcare, identity, API and agent examples | Reference app journeys pass with durable adapters and operations |
| W15 | Compatibility and support lifecycle | SemVer, LTS, deprecation, upgrade assistant, provider/module support matrix | Supported upgrade paths verified from prior releases |
| W16 | Production qualification | Full adversarial, chaos, security, performance, recovery and operational signoff | Production qualification dossier signed by independent owners |

### W0 mandatory commands/evidence

Run from the canonical checkout and retain exact output:

- `git rev-parse HEAD`, `git status --porcelain=v2`, archive digest;
- `rustc -Vv`, `cargo -V`, target list and linker/toolchain versions;
- `cargo metadata --locked --format-version 1`;
- workspace package/feature graph and public API registry;
- `cargo fmt --all -- --check`, `cargo check --workspace --all-targets --locked` where supported;
- test suites split by kernel/framework/provider/conformance/fixtures;
- DB integration tests against actual PostgreSQL and MySQL versions supported;
- architecture guard and dependency graph reports;
- KF/RF traceability and owner review.

Commands that are not run must be recorded as `NOT_RUN`, with environment reason and owner. Do not substitute a prior archive report for current checkout evidence.

## V4.14 Production gates and non-negotiable acceptance criteria

### Architecture

- Every crate/package has one owner, one layer, one purpose and one canonical dependency policy.
- Kernel has no framework/application/vendor I/O dependencies.
- Public application fixtures compile using only the documented facade and feature profile.
- No forbidden dependency edge or unapproved public API is introduced.
- No duplicate host lifecycle, registry, activation authority or policy engine remains without a documented transitional reason.

### Developer experience

- A new developer can generate, run, test and package a minimal app using documented commands without reading private crate internals.
- Generated applications contain no secrets and no insecure production defaults.
- Every CLI command has tests, stable exit codes, JSON output and actionable diagnostics.
- At least one enterprise reference app is maintained as a consumer-only fixture outside the framework workspace.

### Kernel

- Every kernel public type has a reason to exist in the TCB.
- Kernel dependency graph is reviewed and minimized.
- Kernel property/fuzz/compile-fail/API-compatibility suites pass.
- No unreviewed unsafe code, hidden global state or I/O provider dependency.

### Security and data

- Verified identity and authorization cannot be forged through caller input or public constructors.
- Tenant isolation is proven across DB, cache, storage, jobs, events, search, logs/audit and admin paths.
- PostgreSQL and MySQL are qualified separately; unsupported provider semantics are explicit.
- No critical/high security defect remains open without an approved, expiring risk acceptance.

### No-rebuild

- D0/D1/D2 activation uses immutable generation identity and durable authority.
- Host executable digest remains unchanged for a no-host-rebuild test.
- D2 module signature, provenance, ABI, compatibility, grants and quotas are verified before execution.
- Activation survives controller/process crash and uncertain commit.
- In-flight operations remain pinned to their generation.
- Rollback is a new authorized activation and stale controllers are fenced.
- Host restart, service interruption and fleet convergence claims are separately measured.

### Reliability and operations

- Backup restore is tested, not just backup creation.
- Recovery after process kill, DB connection loss, broker outage and node partition is demonstrated.
- RPO/RTO are defined per data class and deployment profile.
- Every critical operation has bounded timeout, retry policy, idempotency strategy and observable terminal state.
- Graceful shutdown drains within a configured deadline and does not silently abandon durable work.

### Performance

- P50/P95/P99/P99.9, throughput, CPU, memory, allocations, queue and DB pool waits are recorded for agreed workloads.
- Performance regression gates are stable on pinned runners and do not rely on a single run.
- Resource exhaustion is bounded and produces a controlled error, not process-wide instability.

### Supply chain

- Release artifact digest is bound to provenance and SBOM.
- Signer identity and trust policy are independently verifiable.
- Rollback/freeze/tampering and compromised-key scenarios have tested recovery procedures.
- Build and signing credentials are not available to application serving processes.

## V4.15 Governance, ownership and decision rights

| Role | Owns | Cannot unilaterally do |
|---|---|---|
| Kernel maintainer | Kernel API, TCB, dependency minimization, compatibility | Add framework feature implementations to kernel |
| Framework capability owner | Capability contract, implementation, tests, docs and support | Change kernel invariants or grant control authority |
| Application team | Product domain, user journeys, business policy and application adapters | Bypass framework security or mutate runtime activation authority |
| Security owner | Threat model, identity/policy controls, key lifecycle and risk review | Treat unverified evidence as proof |
| Data owner | Schema, migration, retention, backup and provider qualification | Claim provider parity without tests |
| Release owner | Build, provenance, signing workflow and release channel | Allow serving process to sign its own runtime updates |
| SRE/operator | SLO, rollout, incident response, DR and runbooks | Change policy or grant privilege without authorized workflow |
| Architecture governance | ADRs, package ownership, exceptions and dependency policy | Delete historical evidence or close unverified milestones |

Every exception must include owner, scope, rationale, compensating control, expiry date, removal plan and evidence.

## V4.16 Principal risks and adversarial review

| Risk | Why it can invalidate the design | Required mitigation / proof |
|---|---|---|
| Kernel becomes a god crate | TCB grows and every feature change becomes high-risk | Narrow ownership, dependency budget, kernel API review and module disposition |
| Framework facade becomes a god API | Public surface becomes unstable and impossible to support | Curated prelude, API registry, profiles and deprecation policy |
| Three layers become three services | Network latency and distributed complexity without benefit | Keep logical layers in one process by default; extract only on measured boundary |
| No-rebuild bypasses release controls | Runtime code injection and supply-chain compromise | Signed artifacts, provenance, immutable generations, grants, fencing and audit |
| D0 classifier is trusted as authority | Malicious or semantic code change may be misclassified as data/config | Planner is advisory; policy independently validates artifact class and effect |
| Manifest declares its own permissions | Confused deputy / privilege escalation | Manifest requests only; trusted authority issues scoped grants |
| Rust ABI assumed stable | Host/plugin incompatibility and undefined behavior | Versioned WASM Component Model/WIT or explicitly versioned C ABI |
| Tenant context is only middleware state | Jobs/cache/search/admin paths escape isolation | End-to-end tenant envelope and negative tests on every path |
| RLS is treated as complete tenant security | Owner/bypass roles and non-table resources escape | Non-owner app role, DB grants, app authorization and whole-system isolation tests |
| Exactly-once is promised | External systems cannot generally guarantee atomic delivery | At-least-once + idempotent effects + reconciliation |
| Feature explosion | Cargo feature unification and combinatorial testing become unmanageable | Small profiles, resolver tests, feature matrix and build graph budget |
| Observability overload | High-cardinality metrics and blocking exporters harm hot paths | Cardinality budgets, bounded queues, sampling and redaction |
| Migrations are assumed reversible | Data loss during rolling upgrade/rollback | Expand-migrate-contract, backups, restore tests and explicit irreversible steps |
| Performance optimized prematurely | Complexity grows without workload evidence | Baseline first, profile, change, benchmark and retain regression evidence |
| Audit history is mutable | Incident and compliance evidence cannot be trusted | Append-only event history, hash/signature protection and access separation |

## V4.17 Research basis and standards mapping

This architecture uses standards as engineering inputs, not as certification claims:

- OWASP ASVS 5.0.0 for application security verification requirements.
- NIST SP 800-218 SSDF 1.1 for secure SDLC practices and evidence.
- SLSA 1.2 for build provenance and supply-chain integrity.
- TUF specification for update metadata, threshold trust, rollback/freeze protection and key rotation design.
- IETF RFC 9700 (OAuth 2.0 Security BCP) for OAuth threat controls; RFC 10017 (published 2026) for browser-based OAuth applications where applicable.
- Rust Reference for the absence of Rust ABI stability guarantees and the limits of `repr(C)`.
- WebAssembly Component Model/WIT for portable typed component boundaries.
- Wasmtime resource limiter, fuel and epoch interruption mechanisms for sandbox resource control; these are mechanisms, not a complete sandbox policy.
- PostgreSQL Row Security documentation for RLS behavior, default-deny behavior and owner/bypass caveats.
- MySQL 8.4 privilege documentation for least-privilege account design and privilege separation.
- OpenTelemetry context propagation for correlation across execution/process boundaries; trace context is correlation metadata, not identity proof.
- Cargo resolver/workspace documentation for feature unification and build-graph behavior.

Primary research URLs reviewed for this V4 decision:

1. Rust Reference — ABI rules and the lack of Rust ABI stability: https://doc.rust-lang.org/reference/items/external-blocks.html and https://doc.rust-lang.org/reference/type-layout.html
2. WebAssembly Component Model / WIT: https://component-model.bytecodealliance.org/ and https://github.com/WebAssembly/component-model
3. Wasmtime Store resource limiters, fuel and epoch interruption: https://docs.wasmtime.dev/api/wasmtime/struct.Store.html and https://docs.wasmtime.dev/api/wasmtime/struct.Config.html
4. The Update Framework specification: https://theupdateframework.github.io/specification/latest/ and https://github.com/theupdateframework/specification
5. SLSA v1.2 and build provenance: https://slsa.dev/spec/v1.2/ and https://slsa.dev/spec/v1.2/build-provenance
6. OWASP ASVS 5.0.0: https://asvs.owasp.org/
7. NIST SP 800-218 SSDF v1.1: https://csrc.nist.gov/pubs/sp/800/218/final
8. OAuth 2.0 Security BCP, RFC 9700: https://www.rfc-editor.org/rfc/rfc9700.html
9. OAuth 2.0 for Browser-Based Applications, RFC 10017 (August 2026): https://www.rfc-editor.org/rfc/rfc10017.html
10. PostgreSQL row security: https://www.postgresql.org/docs/current/ddl-rowsecurity.html
11. MySQL 8.4 privileges: https://dev.mysql.com/doc/refman/8.4/en/privileges-provided.html
12. OpenTelemetry context propagation: https://opentelemetry.io/docs/concepts/context-propagation/
13. Cargo resolver and feature unification: https://doc.rust-lang.org/cargo/reference/resolver.html

Standards mapping must be version-pinned in the compliance matrix. A standard's existence does not prove KELSON conforms. Each mapped requirement needs applicability, implementation owner, test/evidence reference, exception and review date. Formal certification or attestation requires an independent assessment and is outside this architecture plan.

## V4.18 Definition of done for the whole KELSON product

KELSON is eligible for a production-qualified release only when all are true:

1. The kernel is minimal, stable, reviewed and qualified as the foundational TCB.
2. The framework has one supported lifecycle, composition model, public API and capability ownership map.
3. A clean application can be generated and built through the public facade without private-crate imports.
4. Reference applications demonstrate the core enterprise journeys with durable providers.
5. Identity, authorization and tenant isolation pass adversarial end-to-end tests.
6. PostgreSQL and any claimed additional provider pass their own qualification matrices.
7. Jobs, workflows, scheduling, events and transactions survive crash, duplicate delivery and uncertain commits.
8. D0/D1/D2 no-rebuild changes pass signed artifact, compatibility, generation, fencing, recovery and in-flight pinning tests.
9. Control, serving and build/signing authorities are demonstrably separated.
10. Backup/restore, failover, rollout, rollback and incident runbooks are exercised.
11. Performance and resource budgets are measured on reproducible workloads and meet declared SLOs.
12. Release provenance, SBOM, signature and update metadata are independently verifiable.
13. Documentation, API references, tutorials, migration guides and operational runbooks match the shipped behavior.
14. Every accepted exception has an owner and expiry; no critical/high risk is hidden as a pass.
15. An independent reviewer signs the qualification dossier for the exact release candidate.

**Final architecture verdict:** KELSON should be one enterprise framework product with three logical layers—Kernel, Framework/Platform and Application—implemented as a governed modular monolith by default. Its no-rebuild runtime is a major framework capability, not a shortcut around security, compatibility, release engineering or operations. The product succeeds when external application teams can build and operate sophisticated software through the public facade while the internal system remains small at its trust core, modular in its capabilities, explicit in its authority and measurable in its production behavior.


---

# Part II — Developer product, distribution and DX: Laravel / Next.js pattern

---

## 0. Executive decision

KELSON must be experienced by application developers as a coherent, installable framework product, in the same category of developer experience as Laravel or Next.js.

A developer should not begin by cloning the KELSON monorepo, learning its internal Cargo workspace, selecting dozens of crates, wiring infrastructure manually, or understanding the runtime's internal topology.

The intended experience is:

```bash
# Install the KELSON developer tool once
# Windows: signed installer / winget
# macOS: Homebrew tap
# Linux: signed package / install script

kelson new acme-platform
cd acme-platform

kelson dev
kelson check
kelson test
kelson build
kelson start
```

The generated application is an independent Rust project. It depends on the public KELSON framework facade through Cargo. It does not depend on the KELSON source repository or private internal crates directly.

The product has four distinct but integrated surfaces:

1. **KELSON CLI** — installation, project creation, development, diagnostics, package management, build, release and deployment commands.
2. **KELSON Framework** — public Rust library facade (`keel`) and supported capabilities consumed by applications.
3. **KELSON Application Blueprints** — maintained starter templates and profiles for API, web, SaaS, worker, modular monolith and enterprise applications.
4. **KELSON Runtime/Release System** — application execution, deployment artifacts, signed extensions and no-rebuild runtime evolution.

The three architectural layers remain:

- **L0 Kernel:** small foundational contracts and primitives.
- **L1 Framework / Platform:** reusable capabilities and runtime implementation.
- **L2 Application:** software built by developers.

These are logical architecture boundaries, not three separate downloads that every developer must manually install.

### Product principle

**One CLI. One generated project. One primary framework dependency. One coherent lifecycle. Many internal packages.**

The public experience is simple; the implementation underneath remains modular, governed, secure and independently testable.

---

## 1. Research: what Laravel and Next.js actually teach us

### 1.1 Laravel product pattern

Laravel's developer path has several separate parts:

- A Laravel installer CLI is installed independently.
- `laravel new` creates an application skeleton.
- The generated application declares `laravel/framework` as a Composer dependency.
- Starter kits add opinionated application code such as authentication, frontend integration and common conventions.
- Composer resolves and installs framework and third-party packages.
- Framework package discovery and service providers integrate packages into the application.
- The application is developed and deployed as an independent project.

The important lesson is not “ship one Laravel binary.” Laravel separates the project generator, the framework package, the application skeleton, starter kits and third-party packages.

For KELSON, the equivalent should be:

| Laravel concept | KELSON equivalent |
|---|---|
| `laravel` installer | `kelson` CLI |
| `laravel new` | `kelson new` |
| Laravel application skeleton | KELSON application blueprint |
| `laravel/framework` | `keel` public facade crate |
| Composer | Cargo |
| Service providers / package discovery | Explicit KELSON module manifest and registration contract |
| Starter kits | KELSON application profiles |
| Artisan | `kelson` project-aware command suite |
| Laravel package skeleton | `kelson module new` |
| Laravel package workbench | KELSON module conformance workbench |

Do not copy Laravel's dynamic provider discovery literally. Rust benefits from explicit registration, compile-time checks and deterministic composition. KELSON can provide an ergonomic manifest and generator while retaining explicit, inspectable registration.

### 1.2 Next.js product pattern

Next.js separates:

- `create-next-app`, which scaffolds a project;
- the `next` package, which is a dependency of the generated application;
- file and directory conventions that make the framework recognizable;
- `next dev`, `next build` and `next start`;
- optional templates/examples;
- multiple deployment modes, including Node.js, Docker, static export and platform adapters.

The important lesson is that a generator is not the framework. The generated application is a normal project with a pinned dependency graph. The framework CLI operates against that project.

KELSON should similarly separate:

- `kelson new` — project creation;
- `keel` — framework library;
- `kelson dev/build/start` — lifecycle commands;
- `keel.toml` and conventional directories — application conventions;
- deployment targets — standalone binary, container, managed platform or self-hosted environment.

### 1.3 What KELSON must do differently

KELSON is Rust-native and includes no-rebuild runtime capabilities. Therefore:

- Cargo remains the source dependency resolver and compiler.
- The KELSON CLI should be distributed as prebuilt signed binaries, not require every developer to compile the CLI.
- The application should compile into a native executable or a supported container image.
- Dynamic no-rebuild extensions must use a stable, versioned component contract such as a WASM Component Model ABI; they must not rely on an unstable Rust dynamic-library ABI.
- Framework/runtime updates and application updates must be distinguishable.
- A new extension can be activated without rebuilding the host only when its artifact type, ABI, permissions, state migration and runtime policy explicitly permit it.
- The framework must work without a KELSON-hosted cloud service. Cloud control plane features are optional deployment capabilities, not a hidden runtime dependency.

---

## 2. Target developer journey

### 2.1 First five minutes

The first-use path should be:

```text
Install prerequisites
      |
Install KELSON CLI
      |
kelson new my-app
      |
Choose application profile
      |
Generate application
      |
cargo fetch / dependency resolution
      |
kelson dev
      |
Open local application
```

A new developer must not need to:

- clone KELSON's monorepo;
- build internal crates manually;
- configure a private registry for the default public framework;
- understand Kernel internals;
- create a database before the app can boot in development;
- hand-configure dependency injection;
- hand-wire HTTP, logging, telemetry and error handling;
- deploy a control plane to run a local application.

### 2.2 The standard path

```bash
kelson new acme-platform
cd acme-platform

kelson doctor
kelson dev
```

After development:

```bash
kelson check
kelson test
kelson build --profile production
kelson package
kelson release inspect
```

The exact command surface is a proposed UX contract. Existing repository commands must be audited and mapped before implementing aliases or claiming command availability.

### 2.3 Interactive project creation

`kelson new` should offer sensible defaults and optional customization.

Recommended questions:

- Project name and Rust crate name.
- Profile: `api`, `web`, `saas`, `worker`, `modular-monolith`, `enterprise`.
- Database: `postgres`, `mysql`, `sqlite-dev`, `none`.
- API style: REST, RPC, event-driven, mixed.
- Authentication: local identity, OIDC integration, external identity provider, none.
- Tenancy: single-tenant, pooled multi-tenant, schema/database-per-tenant profile.
- Frontend: none, server-rendered, separate frontend integration.
- Runtime mode: embedded application host (default), worker role, advanced multi-process topology.
- Observability: local defaults, OpenTelemetry export, enterprise collector.
- Deployment target: binary, Docker/OCI, Kubernetes bundle, self-hosted package.
- Testing profile: standard, security-hardened, enterprise qualification.

Do not ask users to choose internal crates or internal runtime generations. These are framework implementation decisions.

Provide a non-interactive path:

```bash
kelson new acme-platform \
  --profile saas \
  --database postgres \
  --tenancy pooled \
  --auth oidc \
  --deploy docker \
  --yes
```

All options must be discoverable via `kelson new --help`, machine-readable schema and documented defaults.

---

## 3. KELSON installation strategy

### 3.1 Supported installation channels

The CLI should have official, signed distributions for:

- Windows x86_64 and ARM64 where supported.
- macOS Apple Silicon and Intel where supported.
- Linux x86_64 and ARM64 where supported.

Preferred user-facing channels:

| Platform | Primary | Secondary |
|---|---|---|
| Windows | Signed MSI / MSIX and WinGet manifest | Direct signed ZIP |
| macOS | Homebrew tap and signed/notarized package | Direct archive |
| Linux | `.deb`, `.rpm`, signed repository | Direct tarball / install script |
| CI/container | Pinned OCI CLI image | Direct verified binary |

A shell installer may be provided for convenience, but it must download a pinned release manifest, verify the signing chain and digest, validate the target platform, install atomically and support rollback. Never use an unverified `curl | sh` as the only official installation path.

### 3.2 Rust toolchain relationship

KELSON must define two supported developer modes:

**Managed / recommended mode**
- Install the KELSON CLI from prebuilt signed artifacts.
- The CLI checks for the required Rust toolchain.
- It can explain or guide installation of the supported toolchain.
- Cargo builds the user's Rust application.
- KELSON does not silently replace the user's Rust toolchain.

**Rust power-user mode**
- Install through `cargo install kelson-cli --locked` only if the CLI crate is published and this path is tested.
- This is an alternative, not the default, because `cargo install` builds the binary from source and can be slow or toolchain-sensitive.

Do not make a custom KELSON package manager compete with Cargo. Cargo resolves Rust libraries; KELSON orchestrates application-level workflows and framework modules.

### 3.3 Installer requirements

- Authenticode signing for Windows executables and installers.
- Apple code signing and notarization for macOS distributions.
- Signed repository metadata and package checksums for Linux.
- Release manifest containing version, target triple, digest, signature metadata, minimum OS and toolchain compatibility.
- Atomic installation and upgrade.
- Safe PATH setup with explicit user consent.
- No administrator privilege unless installing machine-wide.
- Uninstall must remove only KELSON-owned files and preserve user projects.
- Offline installation bundle for controlled environments.
- Upgrade rollback if validation or self-test fails.
- Installation logs with secrets redacted.
- SBOM and provenance for CLI release artifacts.

---

## 4. Application generation and blueprint system

### 4.1 Generator is a first-class product

The CLI should not simply copy a stale directory. It must use a versioned blueprint system.

Blueprints should be:

- versioned independently from CLI;
- tested against supported framework versions;
- signed or integrity-verified;
- reproducible;
- available offline after download/cache;
- upgrade-aware;
- documented;
- supported with a deprecation policy.

Each generated application records the blueprint identity and version in `kelson.lock` or a dedicated project metadata file.

### 4.2 Official first-party blueprints

Start with a small, deeply qualified set.

| Blueprint | Intended user | Included |
|---|---|---|
| `api` | API developers | HTTP, validation, errors, health, OpenAPI, tests |
| `web` | Web/full-stack developers | Routing, server rendering where supported, sessions, forms, static assets |
| `saas` | SaaS teams | Organization/tenant model, membership, authorization hooks, audit, billing integration points |
| `worker` | Background processing | Worker host, queue contract, retries, idempotency, health |
| `modular-monolith` | Larger product teams | Bounded contexts, module contracts, internal ports, integration tests |
| `enterprise` | Regulated/high-governance teams | Secure defaults, policy, audit, observability, deployment and recovery scaffolding |

Do not create 20 starter kits before the core 3–5 work end-to-end. Start with `api`, `saas`, `worker` and `modular-monolith`; add `web` only when the framework has a qualified web/presentation story.

### 4.3 Generated project structure

Proposed default:

```text
acme-platform/
├── Cargo.toml
├── Cargo.lock
├── keel.toml
├── README.md
├── .env.example
├── .gitignore
├── rust-toolchain.toml
├── src/
│   ├── main.rs
│   ├── app.rs
│   ├── interface/
│   │   ├── http/
│   │   └── api/
│   ├── application/
│   │   ├── commands/
│   │   ├── queries/
│   │   └── workflows/
│   ├── domain/
│   │   ├── model/
│   │   ├── events/
│   │   └── policies/
│   ├── infrastructure/
│   │   ├── persistence/
│   │   └── integrations/
│   └── modules/
├── migrations/
├── config/
│   ├── default.toml
│   ├── development.toml
│   └── production.toml
├── tests/
│   ├── integration/
│   ├── contract/
│   └── architecture/
├── deploy/
│   ├── Dockerfile
│   └── compose.yaml
└── docs/
    ├── architecture.md
    └── operations.md
```

The generated structure must not imply that every application needs every directory. `kelson new --minimal` can generate a compact application. The `enterprise` blueprint can generate the fuller structure.

### 4.4 Cargo manifest

Illustrative generated `Cargo.toml`:

```toml
[package]
name = "acme-platform"
version = "0.1.0"
edition = "2024"

[dependencies]
keel = { version = "1", features = ["http", "postgres", "observability"] }

[dev-dependencies]
keel-testkit = "1"

[profile.release]
lto = "thin"
codegen-units = 1
strip = "symbols"
```

This is an example, not a final manifest. Actual edition, feature names, versions and dependency packages must be based on the supported KELSON release and repository manifests.

The public facade should expose supported functionality without forcing application authors to import private implementation crates.

---

## 5. Framework facade and package ecosystem

### 5.1 Public API surface

The application should normally depend on one primary facade:

```toml
[dependencies]
keel = "1"
```

The facade re-exports stable APIs and selects compatible internal implementation packages. It must not re-export every internal type indiscriminately.

Advanced users may add explicit official packages where justified:

```toml
[dependencies]
keel = "1"
keel-postgres = "1"
keel-oidc = "1"
```

Whether a capability is in the facade by default or an optional package must be decided by compile time, binary size, dependency risk and support burden.

### 5.2 Internal crates versus public packages

Three classes:

**A. Private implementation crates**
- Internal workspace packages.
- Not documented as end-user APIs.
- May be renamed, split or merged under governance.
- Must not be imported by generated application code.

**B. Supported public crates**
- Versioned and documented.
- Have compatibility policy and security ownership.
- Have consumer integration tests.
- Can be used directly by advanced developers.

**C. Third-party KELSON packages**
- Integrate through public extension/module contracts.
- Cannot access private runtime internals.
- Must declare compatibility, permissions, resources and ownership.

Do not publish every workspace member merely because it exists in Cargo. Publishing a crate creates a support and compatibility commitment.

### 5.3 Feature selection

Use Cargo features for compile-time optional capabilities, not as a substitute for runtime authorization.

Rules:
- Default features should support the most common safe path.
- Avoid a huge feature matrix with pairwise incompatibilities.
- Features must not silently weaken security.
- Compile-time inclusion is not runtime permission.
- The runtime still verifies grants and policy.
- CI must test default, minimal, supported feature combinations and no-default-features where promised.

### 5.4 Third-party package integration

A KELSON package should declare:

- Package name and immutable version.
- Framework compatibility range.
- Kernel contract range.
- Required features.
- Registration entry point / explicit module descriptor.
- Configuration schema.
- Routes/resources/migrations it contributes.
- Capabilities it requests.
- Required privileges and data access.
- Startup/shutdown hooks.
- Health checks.
- Testkit/conformance version.
- License, maintainer, provenance and support status.

A package must not gain authority merely because it is installed. Installation makes code available; explicit policy grants authority.

### 5.5 Package generator and workbench

Provide:

```bash
kelson module new acme-audit
cd acme-audit
kelson module check
kelson module test
kelson module pack
```

The generated package should include:
- public module contract;
- manifest;
- config schema;
- unit and integration tests;
- conformance tests;
- example host application;
- docs and changelog;
- CI workflow;
- SBOM/provenance configuration.

A workbench application must test the module as a real external consumer would use it.

---

## 6. Developer command model

The CLI should be project-aware, stable and predictable.

| Command | Responsibility |
|---|---|
| `kelson --version` | CLI, framework and toolchain version summary |
| `kelson new` | Create project from official or approved blueprint |
| `kelson init` | Adopt KELSON in an existing Rust project |
| `kelson dev` | Start local application and required local dependencies |
| `kelson check` | Static, config, architecture and compatibility checks |
| `kelson test` | Run unit, integration, contract and configured test profiles |
| `kelson doctor` | Diagnose environment and project health |
| `kelson add` | Add an official capability/package and update manifest |
| `kelson remove` | Remove package and clean registration safely |
| `kelson generate` | Generate handler, module, migration, model, test, policy |
| `kelson db` | Database status, migration plan/apply/verify/rollback where safe |
| `kelson build` | Build application for target/profile |
| `kelson package` | Produce deployable immutable package |
| `kelson start` | Start built application locally or in foreground |
| `kelson inspect` | Inspect config, dependency graph, capabilities and runtime plan |
| `kelson module` | Create/check/test/package module |
| `kelson extension` | Validate, sign-request, inspect and publish supported extension artifacts |
| `kelson release` | Verify, promote and inspect release |
| `kelson deploy` | Deploy to configured target |
| `kelson upgrade` | Plan and apply framework/project upgrade |
| `kelson completion` | Generate shell completions |
| `kelson docs` | Open/search local or version-matched docs |

The command tree should remain coherent. Do not add commands that are wrappers with no stable semantics.

### 6.1 `kelson dev`

Expected behavior:
- Detect project root and validate `keel.toml`.
- Verify Rust toolchain and dependency lock.
- Build with incremental development settings.
- Start the application host.
- Start only explicitly configured local dependencies.
- Stream structured logs with readable default formatting.
- Watch relevant source/config/template files.
- Classify changes using the existing KELSON D0–D3 change model.
- Apply a safe in-process or extension update only when the change is supported.
- Rebuild/restart when required.
- Display the reason for rebuild/restart.
- Expose local diagnostics and health.
- Stop child processes on shutdown and clean up owned resources.

Never promise universal hot reload. The CLI must explain whether a change was data/config-only, policy/workflow, WASM extension or native host code.

### 6.2 `kelson check`

Must validate:
- manifest/schema;
- feature compatibility;
- dependency policy;
- architecture boundaries;
- duplicate or conflicting registrations;
- migrations;
- permissions and capability requests;
- extension ABI and artifact metadata;
- configuration types and secret references;
- unsupported production defaults;
- compatibility with pinned framework/runtime versions.

### 6.3 `kelson doctor`

Must report:
- OS and architecture;
- CLI version and signature status;
- Rust/Cargo version and target;
- linker/build tools;
- Cargo registry access;
- project manifest validity;
- database connectivity if configured;
- required local services;
- certificate/time/crypto environment;
- runtime and extension compatibility;
- likely cause and remediation for each failure.

Diagnostics must avoid leaking environment secrets.

---

## 7. Application lifecycle and runtime model

### 7.1 Local development

The framework is embedded as a library in the application process by default. The local CLI orchestrates build, process lifecycle, logs and watch behavior. It should not require a permanent external KELSON daemon for a basic application.

### 7.2 Production execution

Default production model:
- Compile the application and framework into a native executable.
- Run one application host process per deployment unit.
- Use explicit worker roles or processes when resource isolation, independent scaling or failure containment requires them.
- Package as a minimal OCI image or supported standalone binary.
- Provide graceful startup, readiness, draining and shutdown.
- Use external durable dependencies for production state.

Do not force all applications into a separate control-plane/serving-plane deployment. The control plane is optional unless the selected deployment profile needs fleet management, central policy or remote activation.

### 7.3 Runtime identity

Every application release must identify:
- application ID and version;
- source revision;
- build ID;
- framework version;
- kernel contract version;
- runtime protocol version;
- extension ABI version;
- target OS/architecture;
- configuration schema version;
- migration set;
- artifact digests;
- SBOM and provenance references.

---

## 8. No-rebuild architecture as a first-class developer feature

No-rebuild is not the project generator and not a replacement for ordinary compilation. It is an explicitly supported runtime evolution mechanism.

### 8.1 Developer experience

A developer should be able to inspect change classification:

```bash
kelson inspect changes
kelson dev
kelson extension build
kelson extension verify
kelson extension publish
```

Illustrative output:

```text
Change detected: billing/rules.yaml
Classification: D1 policy/data artifact
Host rebuild: not required
Runtime activation: generation G42 -> G43
Compatibility: verified
Signature: verified
Permissions: within existing grants
Rollback generation: G42 retained
```

For native Rust source:

```text
Change detected: src/domain/billing.rs
Classification: D3 native host change
Host rebuild: required
Runtime restart: required for this deployment mode
```

### 8.2 D0–D3 policy

Preserve the repository's existing D0–D3 classification semantics. Do not silently redefine them during productization.

At a high level, the developer-facing classification should distinguish:
- D0: constrained runtime data/configuration/flags/manifests;
- D1: constrained policy, decision and workflow definitions;
- D2: signed sandboxed executable components such as WASM;
- D3: native host/application code requiring normal build/release.

The exact mapping must be reconciled with the authoritative repository contracts and ADRs before implementation.

### 8.3 No-rebuild safety contract

A D0/D1/D2 update must not activate merely because a developer ran a command or a registry returned an artifact.

The activation pipeline must verify:
1. Artifact identity and immutable digest.
2. Signature and trusted publisher.
3. Provenance and release channel.
4. Revocation and expiry state.
5. Framework/runtime compatibility.
6. ABI/component compatibility.
7. Capability request versus existing authorized grants.
8. Tenant/environment scope.
9. Resource quotas and execution limits.
10. Schema/state compatibility.
11. Initialization and readiness.
12. Atomic generation publication.
13. In-flight request pinning and drain.
14. Rollback and crash recovery.
15. Fleet convergence and evidence where distributed.

The host process must not have signing authority. The runtime must not grant itself new capabilities. Existing requests must remain pinned to the generation under which they began unless the operation contract explicitly supports safe migration.

### 8.4 Developer-visible guarantees

Expose four separate status indicators:
- host rebuild avoided;
- process restart avoided;
- service interruption avoided;
- fleet convergence completed.

Do not compress these into a single misleading “zero downtime” label.

---

## 9. Build and deployment experience

### 9.1 Build output

`kelson build` should:
- validate project configuration;
- resolve locked dependencies;
- validate target and toolchain;
- run configured compile-time checks;
- compile with profile-specific settings;
- embed or reference only approved assets;
- produce build metadata and digest;
- produce diagnostics and a build report;
- avoid silently running production migrations.

### 9.2 Packaging modes

Support:
1. **Native executable** — simplest self-hosted deployment where target compatibility is controlled.
2. **OCI image** — recommended portable enterprise deployment.
3. **Offline release bundle** — binary/image references, signatures, manifests, SBOM, migration plan and deployment metadata.
4. **Managed deployment package** — optional platform-specific output.

A static binary must not be promised unless the selected dependencies, TLS, database drivers, system libraries and target actually support it.

### 9.3 Deployment adapters

Keep a stable deployment contract and independently qualified adapters:
- Docker/OCI;
- Kubernetes;
- systemd/Windows service;
- managed container platforms;
- customer-specific deployment adapters.

The framework must not hard-code one cloud provider as the only production path.

### 9.4 Production start

`kelson start` should be a predictable foreground process command. In production, orchestration systems should supervise the process. The CLI must not pretend to be a production supervisor unless it implements durable supervision, restart budgets, health checks, fencing and upgrade semantics.

---

## 10. Versioning and upgrade model

Use separate version identities, but keep the default application upgrade simple.

### 10.1 Versioned components

- CLI version.
- Framework facade version.
- Kernel contract version.
- Runtime protocol version.
- Extension ABI version.
- Blueprint version.
- Application version.
- Database schema version.
- Deployment adapter version.

### 10.2 Compatibility policy

Each published release declares:
- supported Rust toolchain range;
- supported OS/architecture targets;
- framework/kernel compatibility;
- extension ABI compatibility;
- configuration schema compatibility;
- database adapter versions;
- migration compatibility;
- supported upgrade paths;
- security support window;
- deprecation timeline.

### 10.3 Application update

A developer runs:

```bash
kelson upgrade plan
kelson upgrade apply
kelson check
kelson test
```

The upgrade planner must show:
- package changes;
- breaking API changes;
- configuration changes;
- migration changes;
- extension ABI impact;
- required rebuild/restart;
- rollback limitations;
- required operator approvals.

No automatic destructive migration. No silent major version jump. No rewriting application source without a reviewable patch.

---

## 11. Documentation and learning ecosystem

KELSON needs a documentation product comparable in clarity to mature framework ecosystems.

Information architecture:

1. **Getting Started**
   - prerequisites;
   - installation;
   - create first app;
   - first endpoint/use case;
   - database;
   - tests;
   - build and deploy.

2. **Core Concepts**
   - Kernel / Framework / Application;
   - application lifecycle;
   - dependency composition;
   - modules;
   - configuration;
   - errors;
   - tenancy and security context.

3. **Guides**
   - API application;
   - SaaS;
   - authentication;
   - authorization;
   - database;
   - events/jobs/workflows;
   - observability;
   - no-rebuild updates;
   - deployment and recovery.

4. **API Reference**
   - public `keel` APIs;
   - supported public packages;
   - CLI commands;
   - config schema;
   - module/extension ABI.

5. **Operations**
   - production architecture;
   - scaling;
   - upgrades;
   - backups;
   - disaster recovery;
   - incident response;
   - security;
   - performance.

6. **Migration**
   - supported framework version upgrades;
   - deprecations;
   - automated upgrade checks;
   - compatibility matrix.

Every documentation page must identify the framework version it describes. Examples must compile in CI against the documented release.

---

## 12. Developer tooling and ecosystem

### 12.1 IDE integration

Provide:
- rust-analyzer compatibility;
- generated config JSON Schema;
- completion for `keel.toml`;
- diagnostics for invalid modules and features;
- command palette integration through CLI;
- documentation links from diagnostics;
- optional KELSON language server only if it delivers functionality rust-analyzer and schema tooling cannot provide.

Do not build a custom IDE or language server prematurely.

### 12.2 Testkit

`keel-testkit` should offer:
- application harness;
- ephemeral test configuration;
- fake clock;
- deterministic IDs where appropriate;
- database test fixtures;
- event/job assertions;
- module conformance harness;
- tenant isolation tests;
- authorization tests;
- runtime generation tests;
- failure injection;
- trace and audit assertions.

Testkit must not silently replace production security behavior with permissive mocks.

### 12.3 Observability defaults

Generated applications should have:
- structured logs;
- request/operation correlation;
- trace propagation;
- metrics endpoint/exporter;
- readiness/liveness;
- audit event integration;
- redaction;
- stable service identity and version attributes.

No telemetry export to a KELSON-operated service by default. Local observability must work offline. Any external telemetry must be opt-in and documented.

---

## 13. Registry and distribution topology

This is the implementation topology, not the developer-facing mental model.

### 13.1 Rust packages

- crates.io for approved public Rust packages, if package naming, governance and release policy are ready.
- private Cargo registry for enterprise/private packages.
- Cargo lockfiles and registry checksums for dependency reproducibility.
- Vendoring/mirror support for offline and regulated environments.

Do not publish all internal crates. Publish only packages with an explicit public support contract.

### 13.2 CLI releases

- Official release repository and signed manifests.
- Platform-specific installers.
- Package-manager manifests.
- Version pinning and rollback.
- Separate stable, preview and nightly channels.

### 13.3 Blueprint distribution

- Official blueprint catalog.
- Versioned templates.
- Signed/verified template manifests.
- Local cache and offline mode.
- Compatibility metadata.
- CI qualification before listing.

### 13.4 Runtime and application artifacts

- OCI registry for images.
- Immutable application release bundles.
- Artifact digest and signature.
- SBOM and provenance.
- Promotion between dev/staging/production without rebuilding the artifact.
- Environment-specific configuration external to the immutable artifact.

### 13.5 Extension registry

- Signed extension artifacts.
- ABI and capability metadata.
- Publisher identity.
- Revocation and quarantine.
- Compatibility and rollout channels.
- Tenant/environment allowlists.
- No implicit authority from registry membership.

---

## 14. Enterprise and self-hosted product modes

KELSON must not require a KELSON cloud account to build or run a normal application.

Supported modes:

**Community / local**
- Public CLI.
- Public packages.
- Local application development.
- Self-hosted deployment.
- Local extensions within declared limits.

**Team**
- Shared private package/blueprint registry.
- Team policy and CI integration.
- Release promotion and access controls.
- Shared development conventions.

**Enterprise self-hosted**
- Private registry.
- Private extension registry.
- Central policy and fleet management where needed.
- Audit exports.
- Offline/air-gapped distribution.
- Enterprise identity integration.
- Supportable LTS release channel.

**Managed control plane (optional)**
- Hosted fleet management and release orchestration.
- It must remain an optional management service.
- Applications continue serving if the management plane is unavailable, subject to explicit policy lease/expiry semantics.
- No hidden control-plane call on every request.

Commercial licensing and feature entitlements must be enforced transparently and must not create undocumented runtime kill switches.

---

## 15. Security and supply-chain requirements

- Pin dependencies in applications with Cargo.lock.
- Verify release artifact signatures and digests.
- Generate SBOMs for CLI, framework release and application package.
- Produce build provenance tied to source revision and builder identity.
- Separate build, signing, publication and serving authority.
- Protect release signing keys with hardware-backed or managed key controls appropriate to risk.
- Support key rotation, revocation and recovery.
- Prevent downgrade/rollback to vulnerable releases unless an explicit break-glass policy authorizes it.
- Scan dependencies, licenses and known vulnerabilities.
- Validate blueprint/template provenance.
- Do not execute arbitrary project hooks during `kelson new` without explicit user approval.
- Do not allow third-party packages to execute install-time code by default.
- Redact secrets in CLI logs and diagnostic bundles.
- Keep developer tokens out of source, lockfiles and generated artifacts.
- Provide offline verification and trusted-root update procedures.

---

## 16. Performance and developer productivity targets

Targets must be measured on declared reference hardware and CI environments. These are proposed engineering budgets, not existing performance claims.

| Operation | Proposed target |
|---|---:|
| `kelson --version` warm | < 50 ms |
| `kelson doctor` local basic checks | < 2 s |
| Minimal project generation from local template cache | < 2 s |
| First build | Report baseline; no arbitrary universal target |
| Incremental no-op check | < 1 s target for small fixture |
| Config/schema validation | < 250 ms for standard app fixture |
| Local host startup after build | < 1 s target for minimal fixture |
| CLI installer verification | < 2 s excluding network download |
| Cached blueprint generation | < 2 s |
| Framework facade compile overhead | Track against direct internal baseline |

Performance policy:
- benchmark cold and warm paths separately;
- report p50/p95/p99 where relevant;
- include CPU, memory, disk and network;
- avoid optimizing only toy benchmarks;
- use real application fixtures;
- track binary size and compile time;
- no performance regression waiver without owner and expiry.

---

## 17. Release engineering and compatibility gates

### Gate A — Framework release
- public API review;
- SemVer compatibility check;
- Rust toolchain matrix;
- package publish dry-run;
- clean external consumer build;
- feature matrix;
- docs/examples compile;
- security scan;
- SBOM and provenance;
- signed release.

### Gate B — CLI release
- OS/architecture matrix;
- installer/uninstaller tests;
- signature verification;
- upgrade and rollback;
- PATH handling;
- offline mode;
- clean-machine golden path;
- command compatibility tests.

### Gate C — Blueprint release
- generator tests;
- generated project compiles;
- lockfile reproducibility;
- default profile integration tests;
- security baseline;
- migration and upgrade tests;
- generated docs and CI work.

### Gate D — Runtime release
- startup/shutdown;
- graceful drain;
- crash recovery;
- resource bounds;
- database qualification;
- extension isolation;
- upgrade/rollback;
- operational runbooks.

### Gate E — No-rebuild extension release
- artifact signature and provenance;
- ABI compatibility;
- permission policy;
- resource quotas;
- initialization;
- generation cutover;
- in-flight pinning;
- rollback;
- crash/restart recovery;
- unchanged host digest evidence;
- fleet convergence if distributed.

---

## 18. Golden-path qualification suite

A release is not ready until an independent machine can perform the following without access to the KELSON source checkout.

1. Install CLI from official signed channel.
2. Verify CLI signature and version.
3. Run `kelson new sample-api --profile api`.
4. Confirm generated application has no path dependency into KELSON monorepo.
5. Resolve dependencies from the public registry or approved mirror.
6. Build with the declared toolchain.
7. Run local application.
8. Call a generated health endpoint.
9. Add a module using `kelson module new`.
10. Add a supported package with `kelson add`.
11. Run unit, integration and contract tests.
12. Run architecture and security checks.
13. Build release artifact.
14. Verify digest, signature, SBOM and provenance.
15. Run in a clean container or target host.
16. Upgrade the framework within a supported range.
17. Verify rollback path.
18. Publish and activate a compatible D2 extension without rebuilding the host.
19. Prove unsupported native code changes require normal rebuild.
20. Run without access to KELSON hosted services.

Every result must be tied to exact versions, commit IDs, artifact digests, OS, architecture, toolchain and test environment.

---

## 19. Implementation roadmap

### Phase DX0 — Product contract and source audit
- Inspect existing CLI, facade, templates, package names and commands.
- Map existing capabilities to the proposed Laravel/Next.js product model.
- Identify duplicate generators, stale templates and command conflicts.
- Confirm public crate names and package ownership.
- Ratify command and generated-project contracts.

**Exit:** source-backed inventory, ADR, command contract, package exposure register.

### Phase DX1 — Public facade
- Stabilize `keel` public facade.
- Define supported feature groups.
- Remove application dependence on private crates.
- Build an external consumer fixture.
- Publish dry-run and compatibility checks.

**Exit:** independent application compiles using only supported public dependencies.

### Phase DX2 — CLI foundation
- Build `kelson` CLI command tree.
- Add project discovery and config parser.
- Add doctor/check/version/help.
- Add machine-readable output.
- Build signed cross-platform CLI artifacts.

**Exit:** clean-machine CLI install and diagnostics pass.

### Phase DX3 — Project generator
- Implement `kelson new`.
- Versioned blueprint format.
- Start with API and worker blueprints.
- Add offline cache and integrity verification.
- Ensure generated apps are independent repositories.

**Exit:** generated apps build without KELSON source checkout.

### Phase DX4 — Developer loop
- Implement `kelson dev`.
- Process lifecycle, logs and graceful shutdown.
- Watch/classify changes using existing D0–D3 model.
- Clear rebuild/restart explanations.
- Add local dependency orchestration only where configured.

**Exit:** reliable local development workflow.

### Phase DX5 — Application capabilities
- `kelson add/remove/generate`.
- Database and migration workflows.
- Testkit.
- Config schema and IDE support.
- Official module workbench.

**Exit:** common application development tasks do not require internal crate knowledge.

### Phase DX6 — Build and package
- Release profiles.
- Build metadata.
- Native binary and OCI output.
- Reproducibility and artifact inspection.
- Deployment adapters.

**Exit:** independent deployable application artifact.

### Phase DX7 — No-rebuild product integration
- Expose D0/D1/D2 classification to CLI.
- Complete signed artifact loading/dispatch path.
- Generation activation and rollback.
- Extension registry and developer workbench.
- Host digest and runtime evidence.

**Exit:** independently reproducible no-rebuild qualification.

### Phase DX8 — Enterprise distribution
- Private Cargo registry support.
- Blueprint and extension registries.
- Offline bundles.
- Enterprise policy, release promotion and fleet integration.
- LTS and support lifecycle.

**Exit:** self-hosted/air-gapped enterprise distribution qualification.

### Phase DX9 — Ecosystem
- Third-party package publishing.
- Conformance program.
- Verified templates.
- Documentation portal.
- IDE integrations.
- Marketplace only after trust and governance are mature.

**Exit:** sustainable ecosystem with security and compatibility governance.

---

## 20. Critical design decisions and anti-patterns

### Decision 1: CLI is not the framework

The CLI scaffolds and orchestrates. The application depends on the framework library. The CLI should not be required at application runtime unless a specific operational command is intentionally invoked.

### Decision 2: Cargo is the Rust package manager

Do not invent a parallel dependency resolver. KELSON may add a module catalog and compatibility validation, but Cargo remains responsible for Rust dependency resolution.

### Decision 3: One facade, not one giant crate

The developer sees `keel`. Internally, the framework remains modular. The facade is a curated public API, not a re-export of the entire workspace.

### Decision 4: Generated applications are independent

No generated project may depend on:
- `../../crates/...`;
- a local path into the KELSON repository;
- an unpinned Git branch;
- a private unpublished workspace package.

A developer must be able to build from a clean checkout of their own application.

### Decision 5: Starter kits are code, not magic

Authentication, tenancy and domain scaffolding should be inspectable application code backed by framework capabilities. Developers must understand and customize what was generated.

### Decision 6: No-rebuild is constrained, not universal

Native Rust changes require compilation. D0/D1/D2 updates can avoid host rebuild only when the artifact contract supports it and runtime verification passes.

### Decision 7: No mandatory vendor lock-in

A KELSON application must be deployable on supported self-hosted infrastructure. Managed services may improve operations but cannot be hidden prerequisites.

### Decision 8: Avoid premature marketplace

First make install, scaffold, build, deploy, upgrade and extension verification reliable. Marketplace distribution comes later.

---

## 21. Hard questions that must be resolved before implementation

1. Is `keel` the final public crate name and is it available under the intended namespace?
2. Is `kelson` the final CLI binary name?
3. Which features are part of the default facade versus optional public crates?
4. Does the application host link into the app binary or run as a separately supervised process for each deployment profile?
5. What exact API compatibility guarantee is offered across minor versions?
6. Which Rust toolchain versions are supported?
7. What is the minimum supported Windows/Linux/macOS matrix?
8. Which blueprint is the first golden path?
9. How are migrations coordinated with no-rebuild module updates?
10. What is the exact D0–D3 authoritative contract in the current source?
11. Can the external consumer compile without Git access to KELSON?
12. Which distribution services are optional versus mandatory?
13. What happens if the extension registry or control plane is unavailable?
14. How are signing roots rotated in offline customer environments?
15. Who owns each public package, blueprint and compatibility promise?

---

## 22. Brutal assessment

The previous distribution proposal was too infrastructure-centric. It described registries, OCI images and signing, but did not fully define the developer product.

The Laravel/Next.js lesson is that adoption depends on the complete path:

**Install → Create → Code → Add capability → Test → Build → Deploy → Upgrade.**

KELSON's differentiator should be that this familiar experience is backed by:
- a separately governed Kernel;
- a powerful but coherent Framework;
- a normal independent Application;
- Rust-native performance and safety;
- modular-monolith defaults;
- secure D0/D1/D2 no-rebuild evolution;
- enterprise deployment and operational controls.

Do not optimize the registry architecture before the first clean-machine golden path works. Do not publish every internal crate. Do not require developers to learn the KELSON monorepo. Do not claim no-rebuild for native code.

**Target outcome:** a developer can install KELSON, create an enterprise application in minutes, understand the generated code, use one primary framework dependency, and deploy the resulting application to infrastructure they control. The advanced runtime and governance capabilities should be available when needed without making the basic developer experience complicated.

---

## 23. Research references

### Laravel
- Laravel 13 installation: https://laravel.com/framework/docs
- Laravel 13 starter kits: https://laravel.com/framework/docs/13.x/starter-kits
- Laravel 13 package development: https://laravel.com/framework/docs/packages
- Laravel application skeleton: https://github.com/laravel/laravel

### Next.js
- Next.js installation: https://nextjs.org/docs/app/getting-started/installation
- `create-next-app`: https://nextjs.org/docs/app/api-reference/cli/create-next-app
- Next.js CLI: https://nextjs.org/docs/app/api-reference/cli/next
- Deployment: https://nextjs.org/docs/app/getting-started/deploying
- Self-hosting: https://nextjs.org/docs/pages/guides/self-hosting

### Rust and Cargo
- Cargo book: https://doc.rust-lang.org/stable/cargo/
- Publishing packages: https://doc.rust-lang.org/cargo/reference/publishing.html
- `cargo install`: https://doc.rust-lang.org/cargo/commands/cargo-install.html

### Security and release engineering
- TUF: https://theupdateframework.io/
- SLSA: https://slsa.dev/
- OWASP ASVS: https://asvs.owasp.org/
- NIST SSDF: https://csrc.nist.gov/pubs/sp/800/218/final

---

# Part III — Detailed enterprise capability requirements retained from V2

> **Interpretation:** The following material is retained to preserve detailed product, operational and acceptance requirements. V6 Part I controls all top-level architecture and layer terminology. The older V2 roadmap is reference history; Part V contains the controlling W0–W16 execution sequence.

# 0. Executive decision (V2/V3 retained reference material; read with V4 controlling architecture)

KELSON is to become a **product-grade application framework on which independent teams can build serious business software**: multi-tenant SaaS, enterprise workflow systems, ERP/CRM platforms, commerce systems, healthcare operations software, internal enterprise applications, identity-sensitive B2B products, API platforms and agent-enabled applications.

The product promise is not that KELSON magically makes every application secure, scalable or compliant. The promise is that KELSON gives application teams a coherent set of typed building blocks, safe defaults, consistent lifecycle rules, reusable enterprise capabilities, useful developer tooling and verifiable operational controls so they do not need to reinvent those foundations for every product.

The architecture remains a **modular monolith**:

- One framework product and one default application-facing dependency: `keel`.
- One application composition root and one boot/readiness/drain/shutdown lifecycle per host process.
- Internal framework modules communicate in-process through typed contracts by default.
- Internal Cargo packages are implementation and ownership boundaries, not separate products or microservices.
- Database, cache, broker, object storage, key services and external providers remain infrastructure dependencies behind explicit adapters.
- Replicas, worker roles, extension sandboxes and a separately operated control plane are deployment choices justified by trust, scaling or availability requirements—not the default decomposition of every module into a service.
- The public API, compatibility policy and application experience are independent of internal crate layout.

**The 1000x ambition is not an engineering metric.** It must be translated into verifiable product outcomes: less application boilerplate, fewer security footguns, shorter time to first working application, consistent failure handling, lower integration cost, measured performance, easier operations and reliable upgrades. No multiplier claim may be used as evidence.

## 0.1 The actual product outcome

A developer should be able to create an application using the facade, define bounded business modules, use built-in identity/authorization/tenancy/data/runtime capabilities, run a complete local environment, execute realistic tests, package a signed artifact, deploy it using a supported topology, observe its behavior, and upgrade or recover it using documented procedures.

An enterprise engineering organization should be able to:

- establish common application conventions across multiple teams;
- enforce architecture and security rules through tooling and CI rather than wiki guidance alone;
- supply its own adapters and internal modules without forking the framework;
- keep business logic independent of infrastructure vendors;
- qualify database and module compatibility explicitly;
- collect evidence for security, change management, reliability and software supply-chain controls;
- operate the framework in one process, replicated processes or isolated worker roles without changing the application’s logical architecture.

## 0.2 What this specification is and is not

This document is a target specification. It does not mean all listed capabilities exist or are production-qualified in Increment 18. A capability can be in one of six states: `EXISTING_UNVERIFIED`, `IMPLEMENTED_UNQUALIFIED`, `QUALIFIED`, `PROPOSED`, `DEFERRED` or `REJECTED`. The implementation inventory must assign one state with evidence to each capability.

This proposal does not authorize mass crate merges, directory deletion, public API expansion, standards certification claims or the automatic closure of KF/RF milestones.

---

# 1. Product principles and hard constraints

## 1.1 One framework, not one giant crate

The word *one* refers to one product, one supported developer model, one application composition model, one set of lifecycle and authority semantics, and one coherent compatibility policy. It does not mean one source file, one Cargo crate, one database table or one binary for every privileged duty.

The facade must remain a thin and coherent integration surface. It should expose stable application concepts and orchestrate composition; it must not duplicate lower-level implementations or become a universal service locator.

## 1.2 Opinionated core, replaceable infrastructure

KELSON should be opinionated about security, lifecycle, application composition, failure semantics and evidence. It should be replaceable at infrastructure seams where there are real alternatives. A domain service must not need to know whether a repository uses PostgreSQL, MySQL or an enterprise-managed data service. Conversely, the framework must not erase important differences between providers behind a dishonest lowest-common-denominator abstraction.

## 1.3 Safe defaults with explicit escape hatches

Defaults should be secure and operationally conservative. Escape hatches must be:

- explicit in configuration or code;
- scoped to the smallest possible component;
- observable and auditable;
- covered by tests;
- time-bounded where they are exceptions;
- rejected if they cross an unapproved trust boundary.

There must be no hidden `allow_all`, implicit tenant fallback, permissive production default, unrestricted network egress or silent feature downgrade.

## 1.4 Compile-time guarantees where possible; runtime checks where necessary

Use Rust's type system for stable relationships and authority-bearing values. Use runtime validation for data-driven composition, cross-process contracts, external identity, database policy and dynamic extensions. Do not pretend that compile-time typing can replace authorization or that a runtime registry can replace types.

## 1.5 Vertical slices over abstraction accumulation

A capability is not complete when its trait, registry or schema exists. It is complete when a representative application can use it end-to-end and its failure, recovery, security and operational behavior are qualified.

## 1.6 Evidence is part of the product

A released capability includes source, tests, docs, compatibility declaration, threat/risk treatment, telemetry, runbook and reproducible qualification evidence. `NOT_RUN`, `BLOCKED`, `INFERRED` and `STATIC_ONLY` must never be represented as `PASS`.

## 1.7 Maintainability is a first-class quality attribute

Do not add packages, generic abstractions, metaprogramming, code generation or runtime indirection unless they reduce real complexity or establish a necessary boundary. Every reusable capability needs one canonical owner and one migration path.

---

# 2. Baseline assessment of the current repository

The following facts are derived from Increment 18 repository files, not from an assumption that a design document equals implementation.

## 2.1 Existing foundations

- The repository has a `framework/keel` public facade and generated-application/template material.
- The root Cargo workspace lists 79 members and explicit exclusions; the broader audit inventory reports 100 parsed non-template Cargo manifests. These are different counting scopes and must not be conflated.
- Nine intended umbrella integration packages are listed: `kernel`, `runtime`, `platform-services`, `application`, `build`, `control`, `release`, `adapters` and `testkit`.
- The repository contains granular `platform/keel-*` implementation packages alongside the umbrella packages. Their coexistence is a migration state, not proof that package consolidation or public API closure is complete.
- The handbook has dedicated guidance for app development, runtime, identity/tenancy, data/adapters, HTTP/API, extensions/WASM, AI/MCP, control plane, SDLC, operations, testing, CLI, user journeys and subsystem integration.
- Examples include minimal/reference hosts, worker hosts, appointments, orders, OAuth2, counter/echo and multi-tenant SaaS shapes. Some examples explicitly use in-memory stores and must not be presented as production data patterns.
- The existing One Framework ADR and Constitution v3 are marked `PROPOSED / NOT RATIFIED`.
- Increment 18 adds a mandatory deployment-admission interface to a tenant workflow startup path, but the associated report says the concrete production provider and database/runtime qualification remain outstanding.

## 2.2 Baseline limits that must remain visible

The current README records KF00 passing for repository structure, but KF01 still has governance warnings and the full Python suite has remaining failures. The baseline notes that Rust compilation and database qualification were not run in that environment. The forensic report includes heuristic architecture graph findings that require owner/compiler review. These are audit signals, not conclusive runtime defects.

The plan must not claim:

- full Laravel or other framework parity;
- all framework capabilities are reachable through the public facade;
- every manifest declaration maps to an executable handler;
- all extensions support no-rebuild activation;
- all database adapters have equivalent semantics;
- MySQL tenant isolation is production-ready;
- all KF/RF workstreams are closed;
- the system is enterprise-production-ready today.

## 2.3 Mandatory baseline refresh

Before structural implementation begins, regenerate the repository inventory from the canonical Git checkout and record:

- commit SHA, branch, dirty state and archive digest;
- exact Rust toolchain and target triples;
- locked Cargo metadata, features, package graph and dependency graph;
- all package manifests including excluded templates/fixtures;
- public API export list and consumer-only compile fixtures;
- binaries, examples, feature flags, schemas, migrations and generated artifacts;
- all KF/RF requirements, owners, reports and test evidence;
- exact tests run, skipped tests, failures and environment limitations;
- source-to-report provenance for every baseline claim.

Do not make destructive architectural changes from an archive-only or heuristic graph snapshot.

---

# 3. Who KELSON serves and what each user can do

KELSON is a framework, not a universal application UI. It should make application teams productive while giving platform/operations teams control over reliability and governance.

| Persona | Primary needs | KELSON product outcome |
|---|---|---|
| Application developer | Create features quickly without learning internal crates | One facade, templates, typed operations, local runtime and test kit |
| Domain architect | Keep business boundaries and invariants explicit | Modules, domain contracts, transaction policies and architecture checks |
| Platform engineer | Standardize runtime, database and deployment patterns | Application host, providers, health, configuration, worker roles and adapters |
| Security engineer | Prove identities and constrain authority | Verified principals, policies, tenant scopes, grants, audit, key lifecycle and threat controls |
| SRE/operator | Diagnose, scale, drain, upgrade and recover | Metrics, traces, logs, SLOs, runbooks, readiness and recovery tools |
| Enterprise architect | Prevent architecture drift across teams | Approved module catalog, compatibility policy, dependency rules and governance evidence |
| Extension developer | Add modules without compromising host authority | SDK, versioned ABI, manifest validation, capability grants and sandbox tooling |
| Release engineer | Produce trustworthy and reversible artifacts | Locked builds, SBOM, provenance, signature verification, canary and rollback |
| Product owner | Ship safe product capabilities without framework internals | Stable application-level APIs and understandable failure states |

## 3.1 Developer experience promise

A developer should not have to:

- manually wire dozens of private crates;
- invent their own application lifecycle;
- write a separate retry system for each provider;
- implement tenant checks inconsistently across endpoints;
- create one-off job, event, audit and migration conventions;
- guess which configuration is authoritative;
- maintain undocumented local scripts to build or deploy;
- infer whether an example is safe for production.

A developer should still have to:

- define domain invariants and product-specific authorization policy;
- choose appropriate data retention and privacy rules;
- define real SLOs and capacity expectations;
- review migration and compatibility impact;
- own business-level idempotency and side-effect semantics;
- supply provider credentials and configure secrets safely;
- validate business compliance obligations with qualified experts.

KELSON supplies safe mechanisms; it does not invent the application's business semantics.

---

# 4. Application classes and supported deployment profiles

Do not optimize only for a demo CRUD application. Qualify the framework against reference applications that stress different capabilities.

## 4.1 Reference application suite

| Reference app | Required stress areas | Minimum end-to-end journey |
|---|---|---|
| Multi-tenant SaaS | Tenant hierarchy, subscription entitlements, roles, isolation, configuration, audit | Sign up, create organization, invite user, create data, revoke member |
| Enterprise workflow/ERP | Aggregates, approvals, state machines, workflow, audit, export | Submit request, approve/reject, execute effect, recover failed step |
| Commerce/order system | Inventory consistency, idempotency, payment adapter, outbox/inbox, webhooks | Place order, reserve inventory, process payment result, refund/cancel |
| Healthcare/clinic operations | Sensitive data access, facility hierarchy, consent, audit, strict tenant boundaries | Register patient, schedule, authorize access, record access audit |
| Identity-sensitive B2B | OIDC/OAuth2 integration, sessions, MFA/step-up, delegation, SCIM-style lifecycle where needed | Authenticate, join tenant, obtain least privilege, revoke session |
| API platform | API versioning, rate limits, quotas, client identity, idempotency, schema publication | Register client, issue credential, invoke API, rotate credential |
| Agent-enabled enterprise app | Tool contracts, MCP, model/provider isolation, scoped credentials, approval and audit | Agent requests tool, policy checks, bounded execution, output validation |
| High-write event system | Backpressure, outbox/inbox, ordering, dedupe, replay and lag monitoring | Produce burst, process, crash consumer, recover with no duplicate business effect |

Each reference app needs durable adapters, realistic load, multi-process tests and operational runbooks. In-memory examples remain useful for learning but cannot satisfy production qualification.

## 4.2 Deployment profiles

| Profile | Intended use | Architecture | Required controls |
|---|---|---|---|
| Local development | Single developer | One process plus local dependencies | Safe local secrets, test data, seeded identity and diagnostics |
| CI/test | Deterministic qualification | Ephemeral isolated process/dependencies | Reproducible fixtures, no shared mutable test state, bounded tests |
| Single-node production | Small/controlled workload | One application process, external durable services | Backup, monitoring, safe shutdown and restore proof |
| Replicated monolith | Horizontal serving scale | Multiple identical serving replicas | Shared durable state, idempotency, fencing where needed, readiness and rollout |
| Worker role | Background workload isolation | Same governed release, restricted process role | Separate least-privilege credentials, bounded concurrency and durable leases |
| Control-plane role | Fleet/deployment governance | Separately deployed control authority | Distinct identity, key access, audit, high availability and strict ingress |
| Regulated/isolated | High assurance | Segmented networks, controlled operators and strict data boundary | Key custody, access review, immutable evidence, tested DR and formal change control |

A new process role is justified only by a real trust, resource, scaling, failure or operational boundary. It must not create another competing lifecycle or API contract.

## 4.3 Explicit non-goals for the framework

KELSON should not become an all-purpose product suite that embeds every application's customer screens, billing rules, clinical workflows or business model. The framework can ship optional capability modules and reference modules, but application owners remain responsible for domain behavior and product UX.

---

# 5. Target architecture and canonical boundaries

## 5.1 Logical architecture

```text
Application teams
      |
      v
Public `keel` facade + supported CLI/SDK
      |
      v
Application composition root
  - typed configuration
  - module discovery and validation
  - dependency/capability resolution
  - route/command/query/event/job bindings
  - policy and tenant requirements
  - migration and feature compatibility checks
  - immutable application plan
      |
      v
Application host and runtime
  - readiness and lifecycle
  - execution context and generation pinning
  - request/operation dispatch
  - worker/scheduler coordination
  - bounded concurrency and cancellation
      |
      +-------------------------+
      |                         |
      v                         v
Domain/application modules    Cross-cutting framework modules
  - aggregates                 - identity/session/authorization
  - use cases                  - tenancy/ownership/scopes
  - domain events              - config/secret references
  - workflows                  - audit/integrity/key verification
  - ports                      - telemetry/feature policy
      |                         |
      +-------------+-----------+
                    |
                    v
             Owned infrastructure ports
                    |
        +-----------+------------+
        |           |            |
        v           v            v
    SQL stores   durable jobs   external providers
    cache        event broker   object/file storage
    search       scheduler      identity/KMS/mail/etc.

Separate trust/authority domains:
  Control plane: desired state, enrollment, deployment/fencing/policy authority
  Build/release: isolated build, provenance, signing, qualification and publication
  Serving plane: verified request admission, business execution and bounded jobs
  Governance: ownership, ADRs, exceptions, approvals and risk acceptance
```

## 5.2 Authority boundaries

| Authority | Owns | Must not own |
|---|---|---|
| Kernel | Stable primitives and foundational types | Business policy, network, database or service location |
| Composition compiler | Declaration validation and immutable plan creation | Runtime grant issuance or release signing |
| Application host | Provider lifecycle, readiness, drain and process resource ownership | Global fleet authority or tenant membership decisions |
| Operation engine | Verified operation execution and bounded context | Credential minting or arbitrary control-plane mutation |
| Serving runtime | Request/job admission and generation pinning | Build signing keys or unrestricted deployment authority |
| Security authority | Identity proof, policy, grants, revocation and key trust | Business data mutation outside explicit policy/transaction contracts |
| Data adapters | Persistence and infrastructure-specific behavior | Business authorization decisions |
| Control plane | Desired state, node enrollment, rollout and fencing authority | Per-request tenant business logic |
| Build/release | Artifact construction, attestation, signing integration and promotion | Mutable business data or runtime ambient credentials |
| Public facade | Stable developer API and composition orchestration | Duplicated implementation or private topology leakage |

These are logical roles. Package assignment must follow the ratified ownership register. A package name does not establish authority.

## 5.3 Three non-interchangeable graphs

1. **Source graph:** Cargo packages, features, targets and compile-time dependencies.
2. **Composition graph:** modules, providers, routes, operations, schemas, dependencies and declared capabilities for one application.
3. **Runtime authority/evidence graph:** principals, grants, tenants, artifacts, keys, nodes, leases, generations, attestations and qualification evidence.

A source edge does not confer runtime authority. A composition edge does not prove artifact integrity. An evidence reference does not prove execution. Each graph needs its own schema, validator, source of truth, failure policy and audit trail.

## 5.4 Internal communication rule

Within one process, call typed in-process contracts. Do not insert HTTP, gRPC, a broker or distributed transactions between modules merely because they are in separate crates. Use network communication only when there is an independently justified process boundary, trust boundary, deployment boundary or scaling requirement.

---

# 6. Application architecture: what developers build on KELSON

## 6.1 Default generated application structure

The template should produce a clear and expandable application layout. Names below are target organization, not a claim that every directory currently exists in the templates.

```text
my-enterprise-app/
  Cargo.toml                 # application depends on `keel`, not private KELSON crates
  keel.toml                  # application identity, profile and module declarations
  config/
    base.toml
    development.toml
    test.toml
    production.example.toml  # no committed secrets
  apps/
    api/                     # host/transport composition
    worker/                  # optional restricted worker entry point
  modules/
    identity/                # application-owned identity policies/extensions if needed
    organization/
      module.toml
      domain/
      application/
      ports/
      adapters/
      transport/
      migrations/
      policies/
      tests/
    orders/
      module.toml
      domain/
      application/
      ports/
      adapters/
      transport/
      migrations/
      policies/
  contracts/                 # published API/event schemas
  migrations/                # cross-module migrations only when explicitly owned
  tests/
    integration/
    contract/
    adversarial/
    performance/
  deploy/
    local/
    container/
    kubernetes/              # optional deployment profile
  ops/
    dashboards/
    alerts/
    runbooks/
  docs/
    architecture/
    decisions/
```

Rules:
- `main` is a composition root, not a place for business logic.
- Domain code owns invariants and state transitions.
- Application use cases own orchestration and transaction boundaries.
- Ports are owned by the consuming domain/application boundary.
- Adapters implement ports and are wired in the composition root.
- Transport handlers validate/bind input and map output; they do not contain business rules.
- Migrations have a named owner and dependency order.
- Application modules may be in one Rust workspace, but they must not import internal KELSON crates unless explicitly allowed by the public API policy.

## 6.2 Module contract

Every first-class application module must declare:

- stable module ID and display metadata;
- module version and manifest schema version;
- owner and support classification;
- provided operations, routes, events, jobs and capabilities;
- required module dependencies and version ranges;
- required infrastructure capabilities;
- required authorization actions/resources;
- data ownership and migration namespace;
- lifecycle hooks and readiness conditions;
- configuration schema and secret references;
- telemetry and audit classifications;
- compatibility and deprecation policy;
- security profile and extension permissions;
- test/conformance suite identifier.

A manifest is declarative input, not authority. Unknown critical fields, ambiguous IDs, conflicting bindings, unapproved capability requests, incompatible versions and missing evidence must be rejected before activation.

## 6.3 Application composition pipeline

1. Resolve application root from an operator-controlled path.
2. Load bounded configuration from approved sources.
3. Discover module manifests with strict filesystem rules, symlink controls, size/depth limits and parser limits.
4. Validate schema and reject unknown critical fields.
5. Resolve module versions and capabilities deterministically.
6. Validate source/feature compatibility and dependency cycles.
7. Validate routes, handler closure, schemas and operation IDs.
8. Validate required identity, tenancy and policy requirements.
9. Validate migrations and database engine compatibility.
10. Validate extension artifacts, digests, trust and capability grants.
11. Compile immutable `ApplicationPlan` with deterministic digest.
12. Initialize providers in dependency order.
13. Verify readiness for the operation classes that will be admitted.
14. Publish a new immutable generation atomically.
15. Retain previous generation until in-flight work drains or is fenced.
16. On any boot/activation failure, unwind initialized providers in reverse order and preserve durable recovery state.

No partially initialized plan can accept traffic. Missing required functionality cannot silently become a no-op handler.

## 6.4 Operation model

Every externally or asynchronously invokable operation must declare:

- stable operation ID and version;
- command/query/job/workflow/event-handler kind;
- input/output schema and validation rules;
- required verified identity class, tenant scope and permission;
- resource and ownership constraints;
- transaction and consistency behavior;
- idempotency key scope and retention;
- time/deadline and cancellation profile;
- retry policy and side-effect semantics;
- data classification and audit policy;
- rate/concurrency/resource limits;
- result/error contract and observability dimensions.

A query is not automatically side-effect-free merely because it is named a query. The compiler and tests should verify declared effects where practical; external effects require explicit ports and policy.

## 6.5 Application module interaction

- Synchronous domain interactions use typed application services or explicit domain events.
- An event is not a substitute for a required synchronous invariant.
- Cross-module writes use an explicit application orchestration boundary and shared transaction only when the database/ownership model supports it.
- Avoid unrestricted direct access to another module's tables.
- Read models can be shared through published query contracts; their staleness and rebuild semantics must be documented.
- Cyclic business dependencies are redesigned as a new owning module or explicit orchestration use case, not hidden through service locators.

---

# 7. Unified kernel, object model, node system and polymorphism

## 7.1 Rust-native object model

KELSON must not invent unsafe class inheritance in Rust. Use:

- traits and supertraits for capability contracts;
- generics and associated types for compile-time specialization;
- enums for closed sets and explicit state machines;
- trait objects only at controlled runtime extension seams;
- composition/delegation for shared behavior;
- private constructors and sealed types for authority-bearing values;
- newtypes for IDs, tenant identity, generation, version, policy revision, deadline and digests;
- schema/ABI versioning for persisted or cross-process contracts.

## 7.2 Node taxonomy

Node families may include source, application composition, domain/data, runtime, security, extension, infrastructure, release, governance and evidence nodes. Node IDs identify records; they do not grant authority.

Each node type requires:
- identity and namespace rules;
- owner and lifecycle;
- schema/version;
- immutable versus mutable fields;
- allowed relationship types;
- authorization rules for read/mutate/activate/revoke;
- concurrency and revision model;
- audit and retention rules;
- deletion/retirement semantics.

## 7.3 Relationship model

Edges must be typed and directional: `depends_on`, `provides`, `requires`, `implements`, `owns`, `scopes`, `authorizes`, `publishes`, `consumes`, `activates`, `supersedes`, `attests`, `revokes` and other approved relationships. Each edge type defines cardinality, cycle rules and validation. A generic string edge is not acceptable for security-critical relationships.

## 7.4 Lifecycle state machines

Do not use one universal lifecycle enum for all nodes. Define per-domain state machines and transition authorities. Every transition declares:

- allowed source state(s);
- target state;
- authorized actor/capability;
- required current revision/fencing token;
- preconditions;
- durable mutation and audit record;
- idempotency semantics;
- retry/uncertain-commit behavior;
- compensation or recovery action;
- observable metrics and alerts.

State transition testing must include invalid transitions, duplicate requests, concurrent updates, stale revisions, lost lease, restart and uncertain commit.

## 7.5 Polymorphism and substitution

Implementations of one port must pass a common contract suite. Capabilities and semantic differences must be explicit. Dynamic dispatch is a selection mechanism, never an authorization mechanism. No unchecked downcast, string-based type identity or arbitrary runtime reflection is permitted for security-sensitive decisions.

---

# 8. Composition, dependency injection, scopes and lifecycle

## 8.1 Dependency injection

- Constructor injection is the default.
- No mutable process-global service locator.
- Every dependency has an owner, lifecycle phase, scope, readiness condition and shutdown behavior.
- Scopes include framework/process, application, tenant, request, transaction, job/operation and extension invocation where relevant.
- Shorter-lived handles cannot escape into longer-lived services without explicit lease/ownership semantics.
- Provider resolution is deterministic; ambiguity and cycles are boot errors.
- Security-sensitive services cannot be replaced by an untrusted module or test provider in production profiles.
- Test overrides require explicit test-only APIs and must be impossible in release builds unless authorized.

## 8.2 Resource ownership

Every pool, runtime, task, timer, file handle, temporary directory, HTTP client, telemetry exporter and background supervisor has one clear owner. Shared resources are passed as handles with defined concurrency and shutdown semantics. No provider may spawn untracked detached tasks.

## 8.3 Lifecycle model

Common vocabulary:

`Discover → Validate → Construct → Configure → Initialize → Ready → Activate → Drain → Shutdown → Retire`

This is not one universal machine. Each capability defines its own legal transitions and recovery semantics.

## 8.4 Boot, readiness and shutdown

- **Liveness:** process can make progress or should be restarted.
- **Readiness:** this process may receive a specific class of work.
- **Startup:** critical initialization is complete.
- Readiness should be operation-profile aware; a process may be ready for API reads but not for workflows if the durable queue is unavailable, only if policy explicitly permits that split.
- On shutdown, stop admission, stop new claims, drain requests, finish/cancel work, preserve durable recovery state, flush bounded telemetry/audit, close resources and exit.
- Shutdown must be deadline-bounded and idempotent.

## 8.5 Configuration changes and reload

Configuration has source, schema, precedence, sensitivity, version and reload policy. Immutable/security-critical configuration changes generally require a new validated generation. Hot reload must be explicit and atomic; no partial field-by-field mutation of active services. Tenant-level configuration cannot override platform security policy, credential verification or mandatory audit.

---

# 9. Identity, authorization, tenancy and enterprise access control

## 9.1 Identity lifecycle

Support external identity providers and application-managed identity through explicit adapters. The framework should cover authentication proof, session/token lifecycle, credential rotation, device/session revocation, MFA/step-up hooks, service/workload identities, delegated access, key trust and audit.

A plain principal ID is not a verified principal. Verified identity must be minted only by the trusted verifier path from accepted evidence. Untrusted request fields cannot construct principal, tenant or capability context.

## 9.2 Authorization model

Use an explicit policy contract that can evaluate:

- subject/principal and workload identity;
- action/operation;
- resource and ownership;
- tenant and organizational scope;
- role and permission assignment;
- relevant attributes and risk context;
- grant validity, revocation and policy revision;
- required step-up or approval;
- environmental constraints such as time, network or device posture where configured.

RBAC is useful for role assignment, ABAC for contextual policy, and relationship-based rules for ownership/hierarchy. Do not force every policy into one model. The engine must be deterministic, default-deny, versioned, explainable to authorized operators and tested for equivalence across code paths.

## 9.3 Multi-tenant model

Canonical hierarchy may include:

`Platform → Tenant/Organization → Facility/Clinic/Branch → Department → Team/Project → User/Service Principal`

Hierarchy does not automatically grant parent-to-child privileges. Every traversal and delegation rule must be explicit.

Tenant scope is derived from verified membership/authority, not trusted merely because a client sends a tenant ID. A tenant selection UI is a request; the backend validates it against membership and policy.

Isolation must cover:
- relational tables, RLS and database roles;
- connection pools and transaction/session reset;
- caches and cache keys;
- object/file storage paths and signed URLs;
- search indexes and vector stores;
- job payloads, event envelopes and workflow checkpoints;
- webhooks, notifications and exports;
- telemetry, audit and support tooling;
- backups, replicas, analytics and data deletion.

## 9.4 Delegation and elevation

Delegated grants must be attenuable, purpose-bound, time-bounded and revocable. A child grant cannot exceed the authority of its issuer. Step-up elevation has explicit reason, scope, duration, approval and audit. Emergency access is exceptional, observable, separately authorized and reviewed after use.

## 9.5 Policy cache safety

Authorization caches must bind to subject, tenant, action, resource, policy revision and relevant grant versions. Revocation and membership changes must invalidate or bound stale decisions. Cache failure must not create a permissive fallback. Define the allowed staleness budget by operation risk; some high-risk actions require online/current checks.

---

# 10. Data architecture and persistence product

## 10.1 Recommended data philosophy

Provide a strong SQL-first data layer with typed entities/value objects, repository ports, transaction/unit-of-work boundaries, safe query composition and explicit database-specific capabilities. Do not make a magic Active Record ORM mandatory. A model may have mapping metadata, but persistence should not become ambient authority or hide transaction boundaries.

The framework should support:
- typed query composition with parameter binding;
- explicit SQL escape hatches with reviewable safety;
- repository and read-model contracts;
- transaction scopes and isolation declarations;
- optimistic concurrency/version fields;
- pagination and cursor contracts;
- bulk operations with bounded memory;
- migration planning and compatibility validation;
- schema introspection/code generation where useful;
- tenant-aware query and write enforcement;
- transaction outbox/inbox;
- data export/import and controlled retention;
- database health and query telemetry without secret/data leakage.

## 10.2 Database support policy

PostgreSQL is the first high-assurance reference path only if live qualification confirms it. MySQL is a separate adapter implementation and cannot be called supported for a feature merely because it compiles against the same trait. Each engine gets a compatibility matrix and behavior suite covering transactions, isolation, locks, uniqueness, JSON, migrations, indexes, generated values and failure behavior.

## 10.3 Transaction rules

- Domain/application code chooses transaction boundaries; adapters implement them.
- A use case must not silently open nested independent transactions when atomicity is required.
- Transaction handles are scoped and cannot outlive their transaction.
- Retry is allowed only when the operation is safe to retry and commit outcome is understood.
- Uncertain commit is reconciled using a durable operation/idempotency receipt.
- Business mutation and outbox intent are atomic when required.
- Consumer inbox/dedup and business effect are atomic where supported.
- Long-running workflows do not hold database transactions across external calls; use checkpoints/sagas/compensation.

## 10.4 Migration governance

Each migration must specify owner, engine, version, checksum, dependency, preconditions, locking impact, estimated duration, data transformation, rollback/forward-fix plan, compatibility window and evidence. Use expand/contract for zero-downtime schema evolution where applicable. Destructive migrations require explicit backup/restore evidence and a rollback or forward-fix decision. Migration order must come from metadata, not filename sorting alone.

## 10.5 Query safety and performance

- Parameterize all values.
- Restrict dynamic identifiers to validated allowlists.
- Bound result size, query time and concurrency.
- Detect N+1 behavior in supported diagnostics where feasible.
- Measure query plans and index needs under representative workloads.
- Define consistency and staleness of read models.
- Avoid exposing raw connection pools to application handlers.

---

# 11. Events, jobs, workflow, scheduling and distributed execution

## 11.1 Delivery semantics

Do not claim exactly-once execution across independent systems. Design for at-least-once delivery with idempotent business effects, durable deduplication, transactional outbox/inbox and explicit recovery. Any effectively-once behavior must state its scope and assumptions.

## 11.2 Job contract

A job definition includes:
- stable job type and schema version;
- payload schema and maximum size;
- tenant/principal/workload context and authority revalidation rules;
- idempotency key and deduplication scope;
- deadline, timeout and cancellation;
- retry/backoff/jitter and maximum attempts;
- concurrency and rate budgets;
- ordering/partition key where required;
- visibility/lease and fencing semantics;
- dead-letter/quarantine behavior;
- progress and result contract;
- audit and telemetry classification.

## 11.3 Worker lifecycle

Worker admission requires verified deployment, current authority, supported schema, compatible handler inventory and current fencing generation. Claims are durable and exclusive according to the store protocol. A worker must not process after lease loss or fencing advancement. Heartbeat, timeout, shutdown and recovery are state-machine transitions, not ad hoc timer callbacks.

## 11.4 Workflow and saga model

Long-running workflows use durable checkpoints and explicit version pinning. Each step declares forward action, idempotency, timeout, retry, output schema, compensation and terminal failure. Compensation is not a magical rollback; it is a business operation that can itself fail and must be recorded. The saga ledger must preserve causality, attempts and operator resolution.

## 11.5 Scheduler

A scheduler occurrence needs a durable unique identity. Define time zone/DST behavior, misfire policy, missed-run catch-up, overlap policy, concurrency limit, leader/fencing protocol and duplicate suppression. Process-local in-memory timers are not the source of truth for production schedules.

## 11.6 Messaging integration

Broker adapters define ordering, partitioning, retention, acknowledgment and redelivery behavior explicitly. Do not hide provider-specific semantics that affect correctness. Every integration needs failure-injection tests for disconnect, duplicate, poison message, backpressure and broker recovery.

---

# 12. API, transport, client SDK and presentation integration

## 12.1 Transport-neutral use cases

Domain and application operations must not depend on HTTP request/response types. Transport adapters map external requests into typed operations and map authorized results into response contracts.

## 12.2 Supported transport roadmap

Prioritize a well-qualified HTTP API (REST-style resources and explicit operation endpoints where needed), webhook ingress/egress and worker/event interfaces. Add gRPC, GraphQL, WebSocket/realtime or MCP surfaces only when they have clear users, security model, tooling and conformance tests. Do not advertise a transport because a crate exists.

## 12.3 API contract governance

- OpenAPI or another canonical schema for externally published HTTP APIs.
- Versioned request/response/event schemas.
- Explicit pagination, filtering, sorting, validation and error envelopes.
- Idempotency support for mutating operations where retries are expected.
- Rate limits, quotas and abuse controls per identity/tenant/client.
- Backward compatibility checks and deprecation telemetry.
- Request size, nesting, decompression, parser and execution-time bounds.
- Safe CORS, CSRF, security headers, SSRF defenses and outbound destination policy where applicable.

## 12.4 Client SDK and frontend integrations

KELSON should generate or publish typed client contracts from canonical API schemas where practical. Official client integration packages may support common frontend/mobile stacks, but the Rust framework must not force all applications to use one JavaScript framework. Generated clients need compatibility/version guarantees and safe authentication handling. Tokens/secrets must never be embedded in browser bundles.

## 12.5 Error model

Use stable machine-readable error codes, human-safe messages, correlation IDs and structured details. Never expose SQL, stack traces, secret values, internal file paths or policy internals to untrusted callers. Distinguish validation, authentication, authorization, conflict, throttling, dependency outage, timeout, cancellation and internal failure.

---

# 13. Configuration, secrets, feature flags and environment management

## 13.1 Configuration contract

Each configuration item needs type, schema version, default, allowed source, precedence, sensitivity, mutability/reload mode, owner and validation. Configuration provenance should be inspectable without printing secret values.

## 13.2 Environment profiles

Ship supported profiles for development, test, staging and production. Production profile must reject development credentials, permissive CORS, disabled authentication, in-memory durable stores, debug routes, weak cookies and insecure TLS. Test profiles may inject fakes only through explicit test harness APIs.

## 13.3 Secret handling

- Store secret references, not secret values, in committed config.
- Resolve secrets through an approved provider at runtime.
- Scope secrets by application, environment, tenant or workload as appropriate.
- Rotate without logging values.
- Avoid copying secrets into manifests, telemetry, job payloads or extension configs.
- Define cache lifetime, refresh, revocation and outage behavior.
- Production signing keys should be held by a dedicated key authority/KMS/HSM/agent boundary where feasible; build jobs should not receive unrestricted long-lived private keys.

## 13.4 Feature and kill-switch policy

Feature flags have an owner, schema, scope, targeting policy, expiration, audit and safe fallback. Security-critical flags must not be mutable by ordinary tenant admins. Kill switches for compromised modules, credentials, routes or integrations require strict authorization, reason and incident audit.

---

# 14. Built-in enterprise capability catalogue

The framework should provide reusable mechanisms and optional modules—not every business feature as mandatory core functionality.

| Capability pack | Framework responsibility | Application responsibility |
|---|---|---|
| Identity foundation | Credential/session verification contracts, principal context, adapters, revocation and audit hooks | Registration policy, tenant invitation rules, user lifecycle and product UX |
| Authorization | Policy contracts, RBAC/ABAC/relationship evaluation, decision cache and explanation controls | Role model, business permissions and risk rules |
| Organization/tenancy | Scope hierarchy, verified membership contracts, isolation propagation | Organization model, delegation semantics and customer-facing tenant UX |
| Data and persistence | Repository/transaction/migration contracts, adapters, query safety | Domain schemas and data ownership |
| API platform | Routing, validation, versioning, rate limits, auth integration, schema publication | Product endpoints and public contract design |
| Jobs and workflows | Durable scheduling, worker leases, retries, checkpoints and observability | Business workflows, compensation and escalation policy |
| Events and integrations | Outbox/inbox, webhooks, delivery receipts, adapter contracts | Event meaning and external integration rules |
| Files and objects | Storage adapter, upload validation, signed access, retention hooks | Business classification, retention and sharing policy |
| Search | Search port, indexing/rebuild lifecycle and tenant-scope contracts | Query semantics, ranking and visibility policy |
| Notifications | Delivery adapters, preference/consent enforcement hooks, templates | Message content, channels and user experience |
| Audit/compliance | Structured, integrity-protected audit pipeline and evidence export | Business event classification and retention requirements |
| Feature management | Typed flags, rollout, kill switch and exposure telemetry | Product experiments and entitlement policy |
| Reporting/export | Bounded export jobs, data lineage hooks and controlled delivery | Report definitions, data access and retention |
| Localization | Locale, timezone, currency and formatting primitives | Translations and regional business rules |
| AI/agent tools | Tool contracts, scoped credentials, approval, audit and sandboxing | Agent use cases, allowed actions and human review policy |
| Billing/entitlements | Optional integration contracts and durable billing events | Pricing plans, invoice rules, tax treatment and subscription policy |

## 14.1 Capability maturity levels

Every capability should publish one maturity state:

- `EXPERIMENTAL`: may change; unsuitable for production use.
- `PREVIEW`: limited supported scenarios and known gaps are published.
- `STABLE`: public contract and compatibility policy are active; automated conformance passes.
- `ENTERPRISE_QUALIFIED`: reliability/security/operations evidence exists for named profiles.
- `DEPRECATED`: migration path and retirement window published.
- `RETIRED`: no longer supported; removal evidence and migration completed.

Cargo presence or a README is not a maturity level.

---

# 15. Security engineering and threat model

## 15.1 Threat model by default

Every capability must document assets, actors, trust boundaries, abuse cases, attack paths, mitigations, residual risks and test evidence. Threat modeling is updated when there is a new transport, provider, data classification, module ABI, deployment role or authority path.

## 15.2 Mandatory security properties

- Default-deny authorization at every protected entry point.
- Verified identity and tenant scope; no caller-forgeable authority context.
- Explicit workload/service identity and least-privilege grants.
- CSRF, SSRF, injection, path traversal, deserialization, request smuggling and resource exhaustion defenses where relevant.
- Bounded parsing, payload size, decompression, recursion, regex, CPU, memory, concurrency and output.
- Secure cookie/session/token handling; no credentials in logs or URLs.
- Key separation, rotation, revocation, audit and recovery.
- Signed and content-addressed release/module artifacts.
- Dependency/SBOM/license/vulnerability controls.
- Database least privilege and tenant isolation.
- Egress policy and secret mediation for extensions and agents.
- Security headers, TLS policy, certificate validation and safe outbound HTTP.
- Audit event integrity and access control.
- Secure defaults in production configuration.

## 15.3 Extension and agent security

Extensions and agent tools are untrusted by default. They receive explicit scoped capabilities rather than ambient host access. WASM imports are allowlisted, and resource limits are enforced by the host. Tool invocation must specify caller identity, purpose, tenant, resource, input schema, maximum output, deadline, idempotency and approval requirements. An AI model's text is never an authority token or policy decision.

## 15.4 Security acceptance

No unresolved critical/high security issue may be silently accepted for a production profile. Exceptions require accountable risk owner, scope, compensating control, expiration/review date and evidence. A source scanner pass alone is not a security qualification.

---

# 16. Observability, SRE and operational excellence

## 16.1 Signals

Provide structured logs, metrics, traces, audit records and profiling hooks. Correlate HTTP request, operation, transaction, job, workflow, event, tenant, module version, runtime generation and deployment ID using safe identifiers.

## 16.2 Redaction and cardinality

Never emit passwords, bearer tokens, private keys, session secrets, raw credentials or unrestricted sensitive request/response payloads. Tenant/principal identifiers in logs require data classification and access controls. Metric labels must be bounded; high-cardinality identities belong in traces/logs with appropriate privacy controls, not metric dimensions.

## 16.3 Standard operational endpoints

Define separate endpoints/commands for liveness, readiness, startup, dependency health and diagnostic state. Diagnostic output must reveal enough to operate but not expose secrets or sensitive tenant data.

## 16.4 SLO framework

Do not set one global availability or latency number for every application. Supply SLO templates by operation class:

- interactive reads;
- interactive writes;
- long-running workflows;
- background jobs;
- event consumers;
- administrative/control-plane actions;
- release/activation actions.

Each SLO specifies SLI, calculation, window, target, error budget, exclusions, owner and alert response. RPO/RTO are defined by data criticality and deployment profile.

## 16.5 Failure behavior

Every dependency has timeout, retry policy, breaker/bulkhead behavior if appropriate, degraded mode, queue/backpressure behavior and operator signal. Retries must be bounded, jittered and safe for the operation. Avoid retry storms and synchronized retry waves. A cache outage must not become an authorization allow. A database outage must not lose durable work. A control-plane outage may permit only a pre-authorized bounded serving window if explicitly designed and risk-approved.

## 16.6 Runbook requirements

Every production-qualified capability needs operator procedures for install, config, health, scale, drain, upgrade, rollback, key rotation/revocation, schema migration, backup, restore, failover, quarantine, incident evidence collection and safe shutdown.

---

# 17. Performance, capacity and scalability engineering

## 17.1 No arbitrary performance promises

KELSON should not advertise an unqualified `1000x` speed claim, one universal RPS number or an unexplained latency target. Performance depends on application behavior, database, hardware, workload, deployment topology, network and durability settings.

## 17.2 Required benchmark suite

Create reproducible workloads for:
- cold boot and warm boot;
- composition graph compilation;
- route/operation dispatch;
- identity verification and policy evaluation;
- tenant-bound repository read/write;
- transaction commit and outbox publication;
- job claim/heartbeat/completion;
- scheduler due-occurrence evaluation;
- event consume/dedupe;
- module staging/validation/activation;
- telemetry overhead;
- memory growth and connection-pool saturation;
- graceful drain and restart recovery.

Each benchmark records hardware, OS, Rust toolchain, build profile, features, dataset, concurrency, warmup, sample count, percentiles, variance, throughput, memory, CPU, database configuration and raw output. Baselines must be versioned; performance regressions require investigation and owner-approved budgets.

## 17.3 Capacity model

For each reference application, define:
- expected average/peak requests and job arrival rates;
- burst factor and duration;
- per-operation CPU/memory and DB query budget;
- pool sizing and connection budget across replicas;
- queue depth and age budgets;
- storage growth and retention assumptions;
- tenant count and noisy-neighbor behavior;
- network and external provider quotas.

Run peak and overload tests with headroom. Measure graceful degradation, not only peak throughput. Scale tests must prove no cross-tenant leakage, duplicate side effect or loss of durable work.

## 17.4 Performance acceptance

Every changed hot path should have a before/after benchmark. Set relative regression limits after establishing statistical baseline and representative workloads. Framework overhead must be measured separately from business, DB and network cost. Do not optimize for a microbenchmark while worsening end-to-end behavior.

---

# 18. Extension, plugin and no-rebuild system

## 18.1 Supported extension surface

Start with a stable, versioned module manifest and capability contract. Use WASM/component modules for untrusted or independently versioned dynamic code after the host ABI, quotas and sandbox are qualified. Ordinary in-process Rust modules remain compile-time-linked unless a distinct, reviewed mechanism proves otherwise.

## 18.2 Extension manifest

An admitted extension declares identity, version, artifact digest, signature, ABI version, required host capabilities, requested grants, tenant/application scope, resource budget, data classification, dependency constraints, migration requirements and provenance/evidence references.

## 18.3 Activation protocol

`Discover → Parse → VerifyDigest → VerifySignature → VerifyTrust/Revocation → CheckABI → CheckCapabilities → CheckPolicy → Stage → InitializeInSandbox → Readiness → CommitGeneration → Observe → RetireOldGeneration`

Any failure leaves the active generation unchanged. Activation is fenced and durably recorded. Rollback targets a known, still-trusted artifact. Revocation blocks new admission and triggers bounded drain/termination of affected instances.

## 18.4 No-rebuild definition

No-rebuild means a supported module change can be activated without rebuilding or relinking the host binary under the published ABI and compatibility contract. It does not mean arbitrary Rust source code can be changed at runtime. Qualification must prove unchanged host digest, exact extension digest, ABI/import compatibility, no host build invocation, generation transition, in-flight work behavior, crash recovery, rollback, revocation and resource cleanup.

## 18.5 Marketplace later, not first

A public marketplace/catalog is deferred until private distribution, artifact trust, revocation, audit and tenant-scoped capability grants are production-qualified. A catalog UI does not make extensions safe.

---

# 19. Control plane, nodes, distribution and release

## 19.1 Control plane

The control plane manages desired state, enrollment, node identity, deployment authorization, policy publication, rollout, supervisor fencing, reconciliation and operator audit. It should not handle ordinary customer business requests.

## 19.2 Node lifecycle

Node identity must be proven by enrollment credentials/attestation and policy. A node ID alone is not identity. Define states and transitions for candidate, enrolled, verified, ready, active, draining, quarantined, revoked and retired. State transitions must be durable, fenced, idempotent and auditable.

## 19.3 Serving plane

The serving plane verifies request and workload contexts, selects a compatible immutable generation, enforces tenant/resource policies, executes bounded work and emits audit/telemetry. It does not possess release signing keys or unrestricted control-plane credentials.

## 19.4 Deployment and rollout

Support immutable artifacts, explicit environment promotion, canary, health gates, pause, rollback and operator-approved override. Deployment records bind artifact digest, source revision, build provenance, schema compatibility, configuration revision, module inventory and policy version.

## 19.5 Release supply chain

- Pinned toolchain and controlled build environment.
- Build and signing identity separation.
- SBOM, vulnerability/license review and provenance.
- Signed artifact and manifest.
- Verifier policy for signature, digest, provenance, key validity/revocation and compatibility.
- Immutable release storage and audit.
- Installer, repair, upgrade and rollback qualification on supported OS/architecture matrix.
- Artifact retention and reproducible evidence.

---

# 20. Developer experience and CLI product

The CLI should be the supported front door to the framework lifecycle. Command names below are target UX and need reconciliation with the actual `kelson-cli` implementation before being frozen.

| Command family | Developer/administrator outcome |
|---|---|
| `new` | Create app/module/adapter/extension from supported templates |
| `dev` | Start local application and declared dependencies with useful diagnostics |
| `check` | Validate manifests, architecture, config, routes, capabilities and dependency graph |
| `fmt` / `lint` | Apply/check canonical formatting and static policy |
| `test` | Run unit/integration/contract/adversarial subsets with explicit profile |
| `test:db` | Start/attach real supported database and run migration/RLS/adapter suite |
| `test:chaos` | Execute bounded fault scenarios in isolated environments |
| `bench` | Run reproducible reference workloads and compare baseline |
| `db:plan` | Show migration plan, lock risk, compatibility and estimated impact |
| `db:migrate` | Apply approved migrations under locks/leases and record evidence |
| `module:inspect` | Display module manifest, dependencies, grants and compatibility |
| `module:verify` | Verify digest, signature, trust, ABI and declared capability requests |
| `app:inspect` | Explain compiled application plan and provider/route/operation bindings |
| `doctor` | Diagnose toolchain, config, DB, secret provider, runtime and common errors safely |
| `build` | Build supported target/profile from locked inputs |
| `package` | Produce immutable artifact, SBOM and provenance |
| `release:verify` | Verify artifact and provenance before promotion |
| `deploy` | Deploy to an explicitly configured target with rollout policy |
| `rollback` | Revert to a verified compatible prior release/generation |
| `ops` | Inspect health, leases, queue lag, active generation and runbook links |
| `docs` | Generate/check API, module and configuration references |

The CLI must return structured, actionable errors, stable exit codes, safe JSON output for automation and no secret values. Destructive commands require explicit scope and confirmation unless running under an approved CI policy.

## 20.1 Golden path

The golden path must be tested from a clean machine/container:

1. Install supported toolchain and CLI.
2. Create a new app from template.
3. Configure local DB and secrets using documented development-only path.
4. Run the app.
5. Add a domain module and one command/query.
6. Add a route and authorization requirement.
7. Add a migration and repository adapter.
8. Add an integration test and a negative authorization test.
9. Add an asynchronous event/job with idempotency.
10. Run all checks and view diagnostics.
11. Package a release and verify its provenance/signature.
12. Deploy to staging and execute smoke tests.
13. Roll back and restore a backup in a disposable production-like environment.

Measure time-to-first-success, failure rate and number of undocumented manual steps. The target is a repeatable workflow, not a screenshot demo.

## 20.2 Diagnostics and explainability

For each application plan, developers should be able to inspect:
- which modules were loaded and why;
- which version and feature profile was selected;
- which provider serves each port;
- which routes/commands/jobs map to which handlers;
- which permissions and tenant requirements protect an operation;
- which dependencies are required/optional;
- why startup/activation failed;
- which generation is active and which work pins older generations;
- which migration is pending and its compatibility requirement.

Sensitive values and secret-bearing details must remain redacted.

---

# 21. Testing and qualification architecture

## 21.1 Test layers

| Layer | Purpose | Required evidence |
|---|---|---|
| Unit | Pure logic and state transitions | Deterministic test report |
| Property/model | Invariants over generated inputs and state sequences | Seed, properties, failing case and minimized fixture |
| Contract | Every adapter/implementation obeys owned port semantics | Shared conformance report per provider/version |
| Integration | Real DB, broker, filesystem, network and key provider behavior | Environment/container image, schema state and logs |
| End-to-end | Representative user journey from ingress to persistence/side effects | Trace, durable state assertions and cleanup proof |
| Security/adversarial | Forgery, escalation, replay, tenant substitution, malformed inputs and abuse | Threat ID, test mapping and result |
| Concurrency | Races, ordering, fencing and duplicate execution | Reproducible schedules/seeds and invariant checks |
| Fault injection/chaos | Crash, timeout, partition, restart, disk pressure and dependency failure | Fault scenario, recovery evidence and residual impact |
| Fuzz | Parser, protocol, ABI, manifest and input robustness | Corpus, sanitizer/toolchain and crash triage |
| Performance/capacity | Latency, throughput, resources and overload | Versioned workload and raw measurements |
| Compatibility | Public API, schemas, migrations, ABI and consumer projects | Compatibility matrix and migration fixture |
| Operational rehearsal | Install, upgrade, rollback, backup, restore, failover | Runbook execution record and measured RTO/RPO |

## 21.2 Mandatory negative tests

For every protected operation test: missing identity, invalid identity, expired proof, revoked credential, wrong tenant, wrong resource owner, stale policy revision, denied permission, replay, duplicate request, invalid schema, oversized payload, deadline exceeded, dependency outage, retry, uncertain commit and audit failure according to the operation’s policy.

## 21.3 Rust qualification

At minimum, on a pinned supported toolchain:
- workspace metadata and locked dependency resolution;
- formatting and lint policy;
- library and binary checks;
- all supported target/feature combinations;
- unit and integration tests;
- documentation tests;
- compile-fail/public-surface tests;
- unsafe-code inventory and review;
- dependency/license/advisory checks;
- MSRV compatibility fixture;
- build reproducibility/provenance checks.

Do not assert a pass for commands not run. Use a fresh build environment for release qualification.

## 21.4 Database qualification

Run against real PostgreSQL and MySQL instances at supported versions. Include migrations from previous supported schema, empty install, concurrent migration attempts, tenant role switching, connection pool reuse, RLS bypass attempts, rollback/forward-fix, deadlock, serialization failure, lost connection during commit, restore and failover.

## 21.5 Evidence record

Every qualification run binds to source commit, archive digest, toolchain, target, feature set, dependency lock, database engine/version, container/image, command, test suite revision, start/end time, logs, result and artifact digest. Evidence is immutable or tamper-evident. A new source or toolchain revision invalidates evidence according to the dependency graph.

---

# 22. Compatibility, versioning and upgrade discipline

## 22.1 Independently versioned contracts

Track compatibility for:
- public facade API;
- application module manifest;
- configuration schema;
- persisted database schema;
- event/job payloads;
- WASM/component ABI;
- deployment/release manifest;
- policy bundle format;
- CLI command and automation output.

Do not assume semver of the `keel` crate automatically versions every persisted or cross-process contract.

## 22.2 Compatibility policy

- Stable APIs have published support and deprecation windows.
- Behavioral/security fixes may tighten validation; rejected inputs must be documented.
- Breaking changes require migration guide, compatibility tests and explicit version boundary.
- New fields in persisted/cross-process schema require documented unknown-field semantics.
- Critical unknown fields are rejected; safe extension fields have namespace/version rules.
- Rolling upgrades require N/N-1 compatibility where claimed.
- A downgrade is permitted only when data/schema and artifact compatibility make it safe; otherwise the runbook must specify forward recovery.

## 22.3 Upgrade rehearsal

Each supported release must test clean install, N-1 upgrade, interrupted upgrade, repeated upgrade, configuration migration, DB expand/contract, extension compatibility, rollback where supported, restore from backup and operator recovery. The exact supported source/target matrix is published.

---

# 23. Governance and architecture decision process

## 23.1 Required registries

Maintain authoritative, version-controlled records for:
- package ownership and disposition;
- public API surface;
- dependency allowlist and exceptions;
- module/extension contracts;
- capability catalog;
- database engine/feature matrix;
- supported platform/toolchain matrix;
- threat/control/test mapping;
- migrations and schema ownership;
- SLO and recovery objectives;
- qualification evidence;
- deprecations and removals;
- accepted risks and time-bounded exceptions.

Do not create several registries that claim authority over the same fact.

## 23.2 ADR/RFC process

A significant change requires a problem statement, constraints, options considered, security/privacy impact, failure model, compatibility/migration plan, operational cost, test evidence and named decision owner. The authorized maintainer group ratifies architecture decisions; tooling or an AI assistant cannot self-approve ownership or risk acceptance.

## 23.3 Exception policy

Every exception has owner, reason, scope, compensating controls, approval, expiry/review date, affected evidence and removal plan. An expired exception returns to blocking state.

## 23.4 Package retirement

A package can be merged/removed only after:
- consumers and dependency edges are enumerated;
- behavior and data schemas are mapped;
- public/private API and feature behavior are preserved or migrated;
- tests and evidence are moved and still pass;
- migration path and rollback are proven;
- owners approve;
- no orphan docs, generated references or build scripts remain;
- source history/provenance is retained.

Duplicate filenames or low apparent activity are not deletion criteria.

---

# 24. Enterprise standards and external alignment

Standards are reference controls and assessment frameworks, not marketing labels. The standards register must be rechecked before each major release and periodically by the security/governance owner.

| Reference | KELSON usage | Important boundary |
|---|---|---|
| OWASP ASVS 5.0.0 | Technical security requirements for web/API application profiles | Stable release remains 5.0.0; bleeding-edge is preview-only, not the production baseline. |
| NIST SP 800-218 SSDF 1.1 | Secure SDLC baseline and engineering practice mapping | SP 800-218 Rev.1 / SSDF 1.2 was shown as an initial public draft in NIST's publication record; do not treat draft as final normative baseline. |
| SLSA v1.2 | Source/build provenance and artifact trust model | Adopt relevant source/build tracks and verify actual builder properties; a provenance file alone is not a level claim. |
| ISO/IEC 27001:2022 + Amd 1:2024 | Organizational ISMS alignment | Framework code cannot certify the organization or its ISMS. |
| AICPA Trust Services Criteria | SOC 2 control design/evidence readiness where relevant | An external audit/attestation is required; framework features alone are insufficient. |
| ISO 22301:2019 | Business continuity and recovery management alignment | RTO/RPO must be owned and tested by the operating organization. |
| OpenTelemetry Specification | Trace/metric/log interoperability and semantic conventions | Pin stable conventions and manage telemetry schema evolution; do not bind dashboards to unstable attributes without review. |
| PCI DSS v4.0.1 | Only for applications and environments in payment-card scope | Scope must be established by the responsible organization and qualified assessors. |
| Rust Edition / toolchain policy | Language/tooling compatibility and reproducible builds | Repository currently declares edition 2021 and `rust-version = 1.92`; assess Edition 2024 and a supported toolchain update as a separate compatibility change, not an incidental upgrade. |

At the planning date, official release records show Rust 1.100.0 was announced on 12 November 2026. KELSON's current manifest baseline is older, so the project should run an explicit dependency/MSRV/edition compatibility evaluation and decide a supported toolchain matrix. Do not update the production toolchain simply because a newer stable release exists.

---

# 25. Quantitative targets: proposed, not yet measured

These are proposed governance targets. Owners must calibrate them against workload profiles and baseline measurements before binding them as release blockers.

| Dimension | Proposed target/guardrail | Measurement rule |
|---|---|---|
| Public developer surface | 100% of official starter apps compile using `keel` plus documented third-party dependencies only | Clean external consumer fixtures |
| Public API ownership | 100% of public exports have owner, docs, compatibility level and tests | Registry-to-source conformance |
| Package governance | 100% of workspace packages have owner, disposition and dependency classification | Cargo metadata vs ownership register |
| App composition | Deterministic plan digest for identical declared inputs | Repeated clean-build comparison |
| Startup safety | Zero traffic accepted before critical providers and readiness checks complete | Fault-injected boot tests |
| Tenant isolation | Zero cross-tenant reads/writes across all protected data planes in adversarial suites | DB/cache/storage/search/event/job tests |
| Authority | Zero caller-forgeable verified principals/grants | Compile and runtime negative tests |
| Data integrity | No lost committed outbox intent; no duplicate business effect under tested retry/replay scenarios | Live DB/broker crash tests |
| Deployment | No artifact activated without digest/signature/trust/compatibility/authority verification | Negative release fixtures |
| Extension safety | Zero unapproved host imports or undeclared capabilities | ABI and sandbox conformance |
| Migration safety | All supported upgrade paths rehearsed; destructive changes have recovery evidence | DB upgrade matrix |
| Evidence | 100% of mandatory release gates have source-bound evidence or an explicit blocker | Release evidence index |
| Security findings | No unresolved critical; high findings require explicit approved risk acceptance and expiry | Security triage ledger |
| Reliability | SLOs, error budgets and RPO/RTO published per production profile | Load, fault and restore exercises |
| Performance | No unexplained material regression against the approved workload baseline | Statistical benchmark comparison |
| Developer onboarding | Clean golden path completes without undocumented manual steps; measure time and failure rate | Fresh environment journey |
| Documentation | Every stable capability has developer, operator, security and compatibility documentation | Capability catalog checks |

## 25.1 Avoid meaningless aggregate scores

Do not report a single "framework completion percentage" unless it is weighted by criticality, evidence level and dependency. Report capability status by profile and gate. Ten thousand passing unit tests do not compensate for missing tenant isolation or a failed restore test.

---

# 26. Master implementation roadmap

Existing KF00–KF23 and RF01–RF18 milestone identifiers remain intact. This roadmap adds product-level coordination; it does not overwrite existing acceptance criteria or history.

## Wave 0 — Preserve baseline and establish truth

**Work:** protect archive and canonical checkout; regenerate manifests/graphs; run all existing guards and tests; record compiler/database/toolchain availability; map packages, APIs, migrations, examples, docs and historical milestones; classify every reported claim by evidence level.

**Exit:** reproducible baseline with source digest, exact commands/results, package inventory, dependency graphs, test failures and owner-backed risk register.

## Wave 1 — Ratify architecture and governance

**Work:** ratify/amend ADR-P0-01; appoint package/API owners; close canonicality/dependency decisions; define public surface and compatibility rules; approve control-plane/serving-plane boundaries; settle standard product profiles; define exception policy.

**Exit:** signed architecture constitution and owner-backed package/API register. No AI/system-generated approval substitutes for maintainer authority.

## Wave 2 — Facade and golden-path application

**Work:** external consumer test; one official starter app; facade-only compile; module manifest; configuration schema; deterministic composition; route/operation/handler closure; boot/readiness/shutdown; actionable CLI diagnostics.

**Exit:** clean environment can create, run, inspect, test and package a non-trivial reference application without depending on internal KELSON crates.

## Wave 3 — Kernel, contracts and type/object model

**Work:** stable newtypes, errors, clocks, deadlines, contexts, node schemas, graph edge semantics, contract versioning, canonical serialization and state-machine invariants.

**Exit:** one canonical owner per shared contract; deterministic graph/type conformance; no authority values forgeable from ordinary input.

## Wave 4 — Domain/application module model

**Work:** bounded-context conventions, aggregate/command/query contracts, domain events, repository ports, application orchestration, module migrations and inter-module interaction policy.

**Exit:** reference SaaS and workflow apps prove module isolation, invariant enforcement and controlled cross-module interactions.

## Wave 5 — Identity, access, tenant and audit

**Work:** verified identity issuance, authentication adapters, sessions, revocation, RBAC/ABAC/relationship policies, tenant hierarchy, delegation, step-up, audit, cache invalidation and cross-plane tenant tests.

**Exit:** forged identity, cross-tenant substitution, stale grant, privilege escalation, replay and revocation attacks are rejected across HTTP, jobs, events, workflows and extensions.

## Wave 6 — Data platform

**Work:** canonical repository/UoW/transaction contracts, PostgreSQL first qualification, migrations, RLS/roles, pool/session hygiene, outbox/inbox, idempotency, storage and search tenant isolation; MySQL separate design and qualification.

**Exit:** live DB integration, concurrency, uncertain commit, migration, tenant bypass, backup and restore suites pass for every claimed supported engine.

## Wave 7 — Runtime and async execution

**Work:** operation engine, generation pinning, worker lease/fencing, scheduler, durable jobs, workflow checkpoints, saga compensation, event delivery, graceful drain, cancellation and recovery.

**Exit:** real multi-process tests prove no stale execution, no lost committed work and no duplicate business effects within documented assumptions.

## Wave 8 — API, integration and developer capabilities

**Work:** stable HTTP surface, validation, schema generation, webhooks, external adapters, typed client SDKs, rate limits/quotas, API versioning, error envelope and developer diagnostics.

**Exit:** end-to-end reference APIs pass contract/security/load/compatibility tests; client generation works from published schema.

## Wave 9 — Extensions, WASM and agents

**Work:** module SDK, ABI versioning, artifact verification, host import allowlists, quotas, capability grants, tool/MCP contracts, approval controls, extension revocation and no-rebuild evidence.

**Exit:** tampered/revoked/incompatible/overprivileged modules cannot activate; sandbox and no-rebuild claims meet the precise definition in this specification.

## Wave 10 — Control plane, nodes and fleet profiles

**Work:** node enrollment/identity, desired-state reconciliation, deployment admission, generation/fencing, replica topology, worker role and control-plane isolation, partition/split-brain recovery.

**Exit:** stale nodes cannot mutate/activate; fleet converges safely under tested partitions, restarts and rollouts.

## Wave 11 — Security, supply chain and enterprise governance

**Work:** threat/control matrix, dependency governance, secure build, SBOM, provenance, signing, key lifecycle, release policy, vulnerability handling, audit retention and standards crosswalk.

**Exit:** release artifacts verifiable under a documented trust policy, and mandatory controls have independent evidence.

## Wave 12 — SRE, operations and capacity

**Work:** telemetry, dashboards, alerts, capacity tests, overload behavior, backup/restore, DR, upgrade/rollback, incident response and runbooks.

**Exit:** independent operations team can deploy, diagnose, scale, restore, upgrade and recover the reference applications within approved SLO/RPO/RTO.

## Wave 13 — Full application portfolio qualification

**Work:** run the SaaS, workflow/ERP, commerce, healthcare/clinic, API platform and agent-enabled reference apps against their functional/security/performance profile.

**Exit:** each reference application has a signed qualification dossier and published supported profile.

## Wave 14 — Production release approval

**Work:** full CI matrix; architecture/security/database/reliability/performance/release/operations reviews; resolve blockers; approve remaining risks; create release candidate; run upgrade and rollback rehearsal.

**Exit:** named accountable approvers sign the release decision for exact artifact digest, source revision, supported matrix and known limitations.

---

# 27. Definition of done for an enterprise-qualified capability

A capability is complete only when all applicable items are true:

1. Product behavior, users and non-goals are documented.
2. Canonical owner and package placement are approved.
3. Public/private API classification is explicit.
4. Contract and schema are versioned.
5. Lifecycle and ownership rules are defined.
6. Failure and degraded-mode behavior is defined.
7. Security threat model and data classification are addressed.
8. Tenant/resource boundaries are enforced where applicable.
9. Observability and alert conditions exist.
10. Unit, contract, integration, negative and adversarial tests pass.
11. Native Rust build and supported feature matrix pass.
12. Real database/provider/runtime tests run where applicable.
13. Performance and resource behavior are measured where relevant.
14. Upgrade, rollback and recovery are tested where applicable.
15. Developer guide, operator guide and troubleshooting docs exist.
16. Evidence is bound to exact source/toolchain/environment/artifact.
17. Known gaps and accepted risks are published.
18. A named owner approves the capability maturity level.

---

# 28. Release qualification gates

| Gate | Required proof | Blocking condition |
|---|---|---|
| G0 Product scope | Supported application profiles, users and requirements | Ambiguous product scope or missing owner |
| G1 Architecture | Ratified ADRs, ownership, dependency policy and graph checks | Unreviewed critical boundary/cycle or missing authority owner |
| G2 Build | Locked reproducible/controlled Rust builds and feature matrix | Build not run or unsupported combinations silently enabled |
| G3 Functional | Reference apps and contracts pass | Critical journey/regression failure |
| G4 Security | Threat map, ASVS-aligned tests, identity/tenant/extension checks | Unresolved critical issue or unapproved high-risk exception |
| G5 Data | DB migration, transaction, isolation, backup/restore and concurrency | Tenant bypass, lost committed data or unqualified claimed DB engine |
| G6 Reliability | Crash, partition, retry, fencing, graceful shutdown and DR | Unsafe stale execution or unrecoverable durable transition |
| G7 Performance | Representative load, capacity and resource profiles | Unexplained regression or workload capacity failure |
| G8 Supply chain | SBOM, provenance, signatures, key lifecycle and verification | Artifact cannot be traced/trusted or release integrity fails |
| G9 Operations | Runbooks, dashboards, alerts, SLOs, RPO/RTO rehearsals | Operators cannot safely diagnose/upgrade/restore |
| G10 Compatibility | API/schema/ABI/config/DB upgrade matrix | Unsupported breaking change or untested upgrade path |
| G11 Documentation | Complete developer/admin/operator/security guides | Stable capability is not independently usable/operable |
| G12 Approval | Named architecture/security/release/operations owners approve exact artifact | Missing approval or hidden risk acceptance |

Status vocabulary must be precise: `PASS`, `FAIL`, `NOT_RUN`, `BLOCKED`, `NOT_APPLICABLE_WITH_REASON`, `RISK_ACCEPTED_UNTIL_DATE`. A test that was not executed is never green.

---

# 29. Major risks and adversarial review

| Risk | How it fails | Required defense |
|---|---|---|
| Facade becomes a god crate | All behavior and policy accumulate in public crate | Thin composition/re-export layer, ownership and module boundaries |
| Monolith becomes tightly coupled | Changes cascade across modules | Architecture tests, ports, bounded contexts and dependency graph policy |
| Abstraction explosion | Framework becomes harder than application code | Concrete consumer proof and retirement rule for abstractions |
| False portability | Common trait hides DB semantics | Explicit capability matrix and per-engine contract suite |
| Tenant ID confusion | Client selects or substitutes another tenant | Verified membership, opaque scope, DB defense-in-depth and all-store tests |
| Stale authority | Revoked grants/workers continue operating | Bounded validity, revalidation, revocation propagation and fencing |
| Retry duplicates side effects | At-least-once delivery repeats a payment/order/etc. | Idempotency receipts, outbox/inbox and side-effect contracts |
| Scheduler split brain | Two leaders execute same occurrence | Durable uniqueness, fencing and multi-session tests |
| Unsafe plugin | Module reaches secrets/network/other tenant data | Host imports, capability grants, quotas, sandbox and revocation |
| No-rebuild overclaim | Source/interface exists but host still rebuilds or unsafe swap occurs | Host digest/process trace and crash/rollback proof |
| Migration outage/data loss | Locking or partial migration breaks production | Expand/contract, rehearsal, restore and explicit forward-fix |
| Observability leaks data | Logs expose secrets or sensitive payloads | Redaction, data classification, tests and restricted audit |
| Control-plane compromise | Fleet signing or rollout authority abused | Separate keys/roles, quorum/approval where appropriate, audit and recovery |
| Supply-chain compromise | Build artifact substituted or provenance forged | Isolated builder, SLSA-aligned evidence, signing separation and verification |
| Documentation drift | Developers follow stale instructions | Generated references, CI link/source checks and golden-path validation |
| Unbounded scope | Framework tries to solve every business problem | Core/optional/deferred classification and reference-app evidence |

## 29.1 Adversarial questions every major review must answer

- Can a request create a verified principal by supplying a crafted payload?
- Can a user select a tenant they do not belong to?
- Can parent organization membership bypass child-level policy?
- Can a repository, cache, object store, job or event access another tenant?
- Can a stale process keep executing after fencing changes?
- Can a duplicate request create two irreversible side effects?
- Can an ambiguous database commit cause data loss or duplicate work?
- Can two schedulers process the same occurrence?
- Can a compromised extension access environment secrets or network destinations?
- Can a module activate with an old key, revoked artifact or stale sequence?
- Can a partial generation become visible?
- Can shutdown discard required work?
- Can a migration deadlock or destroy data without recovery?
- Can a log, trace, export or error disclose a credential or sensitive field?
- Can the published facade accidentally expose an internal unstable type?
- Can an application compile while bypassing mandatory security middleware?
- Can an unsupported database/feature combination boot and fail only after mutation?
- Can the build pipeline produce an artifact that cannot be traced to reviewed source?

Any unanswered critical question becomes a tracked blocker, not a paragraph asserting safety.

---

# 30. Immediate execution backlog

Do not begin with another isolated security interface. Start with the truth baseline and public consumer journey, then select vertical slices.

## EPIC K1 — Repository and evidence baseline

- K1.01 Freeze Increment 18 and canonical Git source identity.
- K1.02 Regenerate Cargo metadata, package list, feature graph and dependency graph.
- K1.03 Enumerate public API and external consumer dependencies.
- K1.04 Re-run all existing guards/tests; classify current failures.
- K1.05 Map KF00–KF23/RF01–RF18 to source, tests, owner and evidence.
- K1.06 Build risk register and package disposition proposal.

**Acceptance:** complete reproducible baseline; no inferred pass; no destructive modifications.

## EPIC K2 — Governance and architecture ratification package

- K2.01 Assign proposed package/API owners for maintainer review.
- K2.02 Reconcile nine umbrella packages with all workspace members/exclusions.
- K2.03 Resolve public/private facade policy.
- K2.04 Decide the source/architecture/composition/runtime graph validators.
- K2.05 Amend/ratify ADR-P0-01 and dependent ADRs through authorized maintainers.
- K2.06 Approve compatibility and exception policy.

**Acceptance:** explicit signed owner decisions; governance records match repository.

## EPIC K3 — Facade-only generated application

- K3.01 Build external consumer fixture from clean directory.
- K3.02 Generate starter application and compile using facade only.
- K3.03 Validate manifest and compile deterministic application plan.
- K3.04 Bind route, command, query and job handlers.
- K3.05 Fail boot on missing/ambiguous required handler or provider.
- K3.06 Prove readiness/health/graceful shutdown.
- K3.07 Add one real DB-backed application example and docs.

**Acceptance:** clean golden-path app works end-to-end with no direct private crate dependency.

## EPIC K4 — Reference application and developer productivity

- K4.01 Multi-tenant SaaS vertical slice.
- K4.02 Enterprise workflow vertical slice.
- K4.03 Durable job/outbox vertical slice.
- K4.04 Tenant adversarial test fixtures.
- K4.05 CLI `doctor` and `app inspect` diagnostics.
- K4.06 Measure first-run time and undocumented steps.

**Acceptance:** a real reference app exercises identity, tenancy, data, event, operations and docs.

## EPIC K5 — Architecture and contract hardening

- K5.01 One owner per foundational type/contract.
- K5.02 Node/edge schema and graph validator.
- K5.03 State-machine transition contracts and model tests.
- K5.04 Feature/target dependency policy.
- K5.05 API schema/compatibility registry.

**Acceptance:** source/composition/runtime graph semantics are separate and machine-checked.

## EPIC K6+ — Security, data, runtime, extension, operations and release

These epics are sequenced according to Waves 5–14. Each must have concrete consumer evidence and cannot close on trait/schema-only work.

---

# 31. Decision requests for maintainers

The following decisions require authorized maintainers; the plan does not self-ratify them:

1. Approve or amend the modular-monolith-by-default product decision.
2. Confirm `framework/keel` as the single supported application-facing dependency.
3. Confirm the nine umbrella packages as candidate ownership boundaries or revise them.
4. Approve the package disposition and no-mass-delete policy.
5. Approve the logical authority separation between composition, host, serving runtime, control plane and release authority.
6. Select the initial supported OS/architecture/database/toolchain matrix.
7. Select PostgreSQL reference qualification profile and define MySQL enablement criteria.
8. Approve the first two reference apps for end-to-end qualification.
9. Appoint package, public API, security and release decision owners.
10. Approve SLO/RPO/RTO ownership model and enterprise support policy.

Until these decisions are made, the document remains a proposed target specification.

---

# 32. Final engineering verdict

The ambition is valid only if KELSON makes application teams materially more effective without making their systems more opaque or fragile.

A strong enterprise framework does not win by offering the largest list of features. It wins by providing a small number of dependable, composable, well-documented contracts that behave consistently under normal load, failure, upgrade, attack and recovery.

The highest-value proof is not another large architecture diagram. It is a real application built with the public facade that can be installed, run, tested, secured, migrated, scaled, observed, upgraded and recovered by a team that did not write the framework.

**The governing goal is therefore:**

> One KELSON framework, one coherent developer experience, modular internals, explicit authority, durable data and lifecycle semantics, replaceable infrastructure, and production qualification backed by reproducible evidence.

No "1000x" claim is accepted without a named baseline, workload, measurement method and repeatable result.

---

# Appendix A — Source and standards references

## Repository sources inspected

- `README.md`
- `Cargo.toml`
- `docs/refactor/P0/RF02/ADRs/ADR-P0-01-unified-framework-and-monolith.md`
- `docs/refactor/P0/RF02/ARCHITECTURE-CONSTITUTION-V3-DRAFT.md`
- `docs/architecture/one-framework/README.md`
- `docs/architecture/one-framework/refactor-roadmap-and-gates.md`
- `docs/handbook/05-application-development.md`
- `docs/handbook/22-user-journeys-and-roles.md`
- `framework/keel/src/lib.rs`
- `tooling/keel-templates/`
- `examples/`
- Existing KF/RF status and evidence files in Increment 18.

## Standards and official references

- OWASP ASVS project and stable release: https://owasp.org/www-project-application-security-verification-standard/ and https://github.com/OWASP/ASVS/releases
- NIST SSDF publications: https://csrc.nist.gov/Projects/ssdf/publications
- SLSA specification v1.2: https://slsa.dev/spec/v1.2/
- ISO/IEC 27001:2022 and Amd 1:2024: https://www.iso.org/standard/27001
- OpenTelemetry specifications: https://opentelemetry.io/docs/specs/
- Rust release announcements: https://blog.rust-lang.org/releases/

Standards links must be rechecked when the specification is ratified and at each major release. This appendix does not imply certification, audit or conformity.

# Appendix B — Concrete end-to-end application execution contract

This example is a reference behavior contract for an application team implementing an order workflow. It is intentionally transport- and database-neutral. It does not claim that the repository currently implements every step.

## B.1 Synchronous order creation

1. **Ingress:** the HTTP adapter applies connection, header, body-size, decompression, parser-depth and request-time limits. Malformed input is rejected before application execution.
2. **Credential verification:** the authentication adapter verifies the supplied credential/session. The trusted identity boundary creates an opaque verified-principal value only after proof, expiry, issuer, audience and replay checks succeed.
3. **Tenant resolution:** the requested organization/tenant is validated against verified membership and current tenant status. The requested tenant identifier is not trusted as authority.
4. **Generation pinning:** the host selects one ready immutable application generation. The request remains bound to that generation for its bounded execution lifetime.
5. **Policy decision:** the authorization layer evaluates subject, action, order resource, ownership, tenant, policy version, risk context and any required step-up. Denial is the default.
6. **Input/domain validation:** transport validation checks schema and shape. Domain validation checks business invariants such as customer eligibility, order state, product availability and price rules.
7. **Idempotency:** a request-scoped idempotency key is validated and bound to the verified principal/tenant and operation. Reuse with different canonical input is a conflict, not a second order.
8. **Transaction:** the use case opens an explicit unit of work. It checks current state/version, writes the order and idempotency receipt, and writes an outbox intent in the same atomic transaction where required.
9. **Commit handling:** known success returns the result. A known rollback returns a safe failure. An uncertain commit is reconciled using the durable operation/idempotency receipt; the application does not blindly rerun a potentially committed side effect.
10. **Response:** response mapping emits only authorized fields, a stable error/result contract and a correlation/operation reference. Sensitive database or policy internals are not exposed.
11. **Audit/telemetry:** security-relevant decision and business outcome are recorded with appropriate redaction and immutable correlation metadata.

## B.2 Asynchronous fulfillment

1. The outbox publisher claims a durable record under a lease/fencing protocol.
2. The publisher emits a versioned event envelope containing event identity, schema version, tenant binding, causation/correlation, producer identity and content digest. It does not include bearer credentials or private keys.
3. The consumer validates envelope schema, producer trust, tenant binding, event version and consumer policy.
4. The inbox deduplication record and consumer business mutation are committed atomically where supported.
5. The fulfillment workflow starts or resumes using a durable workflow ID, version pin, checkpoint and idempotency key.
6. External actions use adapters with explicit timeouts, retry rules, idempotency keys and reconciliation procedures.
7. Failed steps either retry within policy, compensate through a recorded saga action, enter quarantine/dead-letter handling, or require operator intervention. They do not disappear into logs.
8. Completion/failure updates durable workflow state and emits the next event through an outbox.
9. The customer-facing status query is authorized and reads a consistent state/projection with documented freshness.

## B.3 Failure behavior matrix

| Failure | Required behavior | Must never happen |
|---|---|---|
| Invalid credential | Reject before protected use case | Create principal from request fields |
| Wrong tenant | Deny and audit safely | Fall back to default tenant |
| Policy unavailable | Apply declared fail-closed/degraded policy | Silently allow high-risk write |
| Application generation changed | Finish under pinned generation or safely cancel/drain | Mix handlers/config/schema mid-operation |
| DB timeout before commit | Retry only under known safe semantics | Duplicate unguarded mutation |
| Connection lost during commit | Reconcile durable receipt | Assume rollback without checking |
| Outbox publisher crashes | Record remains claimable after lease expiry | Lose committed event intent |
| Consumer receives duplicate | Inbox/idempotency suppresses repeat effect | Duplicate payment/fulfillment |
| External provider timeout | Reconcile by provider operation ID/idempotency | Repeat unknown operation blindly |
| Tenant revoked | Stop new work and revalidate bounded active work | Continue indefinitely on cached authority |
| Extension revoked | Block new calls and drain/terminate under policy | Continue unrestricted host access |
| Shutdown signal | Stop admission, stop claims, drain bounded work | Drop non-durable required work silently |

This reference flow should become a conformance test suite, not remain a diagram in documentation.

---

# Appendix C — Multi-region, data residency and resilience model

## C.1 Regional deployment decisions

Multi-region is not a checkbox. Each application must specify:
- primary write region and allowed read regions;
- data residency and cross-border transfer constraints;
- replication type and lag tolerance;
- consistency model per data class;
- regional control-plane authority and failover policy;
- key custody and key locality;
- event ordering and replay behavior;
- regional outage assumptions;
- RPO/RTO and recovery owner.

Do not enable active-active writes by default. Multi-primary operation requires explicit conflict semantics, global idempotency, ordering, fencing and partition tests. A single-writer/multiple-reader design is a safer first profile for many transactional workloads.

## C.2 Tenant placement

Tenant placement can be shared database/row-level isolation, schema-per-tenant or database-per-tenant depending on scale, risk, residency and customer requirements. These are distinct deployment profiles with different cost, migration, backup and operational consequences. KELSON may expose placement abstractions, but it must not hide the security/operational semantics or promise transparent migration between every topology.

A placement decision must define:
- authoritative mapping of tenant to storage location;
- cache/search/event/object-storage placement;
- connection and pool isolation;
- backup and restore granularity;
- tenant export/deletion process;
- migration and cutover protocol;
- region residency enforcement;
- support and operational ownership.

## C.3 Backup and restore

Backups must be encrypted, integrity-checked, access-controlled and monitored. Define recovery point, frequency, retention, immutability/offline copy where appropriate, key recovery, restore ordering and application compatibility. A backup is not proven until restore tests have been executed and data integrity checked.

Restore qualification includes:
- database snapshot/point-in-time recovery;
- object/file data and metadata;
- event/outbox/inbox/job/workflow durable state;
- key references and trust roots;
- configuration and deployment manifests;
- tenant placement registry;
- audit evidence and retention policy.

Test full-system consistency, not only the database. A restored database with missing object data, keys or workflow state is not a successful recovery.

## C.4 Failover and split-brain protection

- Fencing tokens are monotonic and durable within the relevant authority domain.
- Failover must revoke or expire old writers before a new writer becomes active.
- Network partitions must not allow two active authorities to mutate the same protected resource without an explicit conflict model.
- Region failover must verify artifact, configuration, schema and key compatibility.
- Recovery must include idempotent replay and reconciliation of uncertain operations.
- Failback is a separate controlled operation, not an automatic reversal of failover.

---

# Appendix D — Enterprise support, lifecycle and maintenance policy

## D.1 Release channels

Proposed release channels:

- **Nightly/dev:** rapid iteration, not production-supported.
- **Preview:** limited feature set, explicit breaking-change risk and no production suitability promise.
- **Stable:** supported public API and standard qualification.
- **LTS:** conservative change policy, security/critical fixes and published maintenance window.

The maintainers must define the exact support window and backport policy before the first stable production release. Avoid inventing an LTS duration before the project has staffing and release capacity to honor it.

## D.2 Support matrix

Publish and test an explicit matrix for:
- Rust compiler/MSRV and edition;
- operating systems and CPU architectures;
- PostgreSQL/MySQL versions and features;
- storage/cache/broker providers;
- WASM runtime/ABI versions;
- container/orchestrator versions where supported;
- upgrade-from and migration paths.

Unsupported combinations must fail at build, configuration validation or deployment preflight rather than failing after traffic or data mutation begins.

## D.3 Vulnerability response

A product security process must define private reporting, triage, severity, affected versions, patch/release coordination, advisory publication, dependency update policy, customer notification and backport rules. Response-time targets must be approved and resourced. An unresolved vulnerability must be linked to a risk owner and release blocker/exception.

## D.4 Deprecation policy

Every deprecation records the reason, replacement, affected versions, migration guide, telemetry signal, end-of-support date and removal criteria. Security-critical behavior may require a shorter transition or immediate disablement; the security impact and migration options must be explicit.

## D.5 Enterprise operability

A stable release must include a support bundle mechanism that gathers redacted diagnostic state, relevant configuration metadata, runtime/feature versions and recent health summaries without exporting secrets or tenant payloads. Support access must be authorized, time-bounded and audited.

---

# Appendix E — Capability contract template

Every stable or enterprise-qualified capability must be described using this template.

```text
Capability ID:
Name and purpose:
User personas:
Supported application profiles:
Maturity state:
Canonical owner/package:
Public facade path:
Public/private API classification:
Input and output contracts:
Data ownership/classification:
Required identity and authorization:
Tenant/resource scope:
Required infrastructure capabilities:
Optional capabilities and degradation behavior:
Lifecycle and readiness:
Concurrency/ordering/idempotency:
Timeout/cancellation/retry behavior:
Failure and recovery semantics:
Security threat model:
Audit and observability:
Configuration and secret requirements:
Compatibility/version policy:
Migration/upgrade/rollback requirements:
Performance/capacity profile:
Unit/contract/integration/adversarial tests:
Operational runbook:
Evidence references and source revision:
Known limitations:
Owner approval and review date:
```

A capability page without these details is incomplete for enterprise use.

---

# Appendix F — Reference application qualification dossier

Each reference application must publish a dossier containing:

1. Product scenario and supported users.
2. System context and deployment profile.
3. Module and package map.
4. Data classification and tenant model.
5. Identity and authorization policy.
6. API/event/job schemas.
7. Data model and migrations.
8. End-to-end journeys and state machines.
9. Threat model and abuse cases.
10. Test matrix and exact results.
11. Load model and benchmark results.
12. SLO/SLI, error budget, RPO and RTO.
13. Dashboards, alerts and runbooks.
14. Installation, upgrade, rollback and restore exercise.
15. Known limitations and approved risk acceptances.
16. Source revision, toolchain, artifact digest and evidence index.

The reference suite should deliberately exercise the same platform capabilities through different domain shapes. This catches framework APIs that only work for the first example.


> **V3 update notice:** This file preserves the complete V2 master specification, then appends the V3 research addendum. The addendum clarifies the three-layer developer architecture and supersedes V2 statements where it explicitly sharpens the no-rebuild, DX, runtime, WASM, release, performance and qualification requirements. The V3 addendum is a target design, not implementation evidence.

---

# Part III-A — Original modular-monolith master plan (retained source reference)

> **Reference-only notice:** This is the original modular-monolith proposal preserved verbatim for traceability. It predates the controlling Kernel → Framework → Application model. Its technical requirements remain useful where they do not conflict, but its original roadmap and architecture language do not override V6 Part I or Part V.

# KELSON One Framework — Modular Monolith Master Architecture & Production Plan

**Document type:** Master architecture and engineering execution plan  
**Baseline:** `KELSON-One-Framework-Refactor-18.zip` / `OneFramework-main`  
**Planning date:** 29 November 2026  
**Architecture target:** One Framework, modular monolith by default, governed internal packages, optional distributed deployment  
**Status:** Proposed master plan. It requires architecture-owner ratification before it becomes binding.

---

## 0. Executive decision

KELSON must become **one coherent enterprise framework**, not a loose collection of packages, services, runtimes and utilities.

The chosen architecture is a **modular monolith by default**:

- One product and one supported application-facing facade: `framework/keel` (Cargo package `keel`).
- One logical application composition and lifecycle model.
- Internal capabilities are composed in-process by default.
- Internal Cargo crates remain private implementation units where they provide useful ownership, compile-time, testing, security or adapter boundaries.
- The same framework can run as one process, multiple identical replicas, or role-separated worker/control processes when availability, trust or workload isolation requires it.
- Control-plane authority, serving-plane request execution, and build/release trust remain distinct authority domains even when they share a repository and framework contracts.
- Applications do not depend on internal KELSON crate topology.

**Monolithic does not mean one giant crate, one giant source file, one database table, or one process containing every privileged authority.** It means one application architecture and one developer experience, with cohesive in-process modules and no artificial network calls between internal capabilities.

The public framework must feel unified. The source code must remain modular. Authority must remain explicit. Production readiness must be proven against the exact release candidate.

## 1. Baseline facts and current limitations

The Increment 18 archive contains an existing proposed One Framework architecture. The master plan should strengthen and execute that design rather than create a competing architecture.

### 1.1 Existing repository structure

- The Cargo workspace declares 79 members and explicit exclusions.
- Nine umbrella packages are already identified: `kernel`, `runtime`, `platform-services`, `application`, `build`, `control`, `release`, `adapters`, and `testkit`.
- `framework/keel` is the intended public facade.
- Internal capabilities are spread across `platform/`, `adapters/`, `automation/`, `tooling/`, `crates/`, `conformance/`, `database/`, `examples/`, and related directories.
- The repository contains substantial KF00–KF23 and RF01–RF18 history, conformance fixtures, architecture records, implementation reports, manifests and test guards.

### 1.2 Existing evidence snapshot

The bundled forensic report was generated on 28 November 2026. The associated architecture/refactor status records:

- 722 dependency edges in the recorded KF01 preflight.
- 181 KF01 governance warnings in the recorded status, including unassigned package owners, unresolved canonicality decisions, pending exceptions and pending finding dispositions.
- 21 heuristic candidate architecture-direction violations and one candidate dependency cycle in the forensic graph. These are review signals, not compiler-confirmed defects.
- The source graph and object-model report are evidence graphs inferred from repository content; they are not substitutes for compiler-resolved dependency graphs, type checking, macro expansion or runtime evidence.
- The One Framework architecture and ADR-P0-01 are `PROPOSED / NOT RATIFIED` and decision owners are unassigned.
- Current documentation records unresolved gaps in verified-principal issuance, tenant isolation, runtime integration, PostgreSQL/MySQL live qualification, module activation/no-rebuild proof, and release/upgrade qualification.
- The Increment 18 CONT-18 change adds a mandatory admission interface to the worker startup path, but its own report records that a concrete production provider and native/database qualification remain outstanding.

These counts must be regenerated in the canonical Git checkout before implementation decisions are made. They must not be treated as proof of current runtime behavior.

### 1.3 Immediate governing conclusion

Do not merge all Cargo packages. Do not delete directories based on names or duplicate-file scans. Do not continue adding isolated KF06 abstractions without linking them to the One Framework architecture. First ratify package ownership and architecture boundaries, then execute narrow vertical slices with native, database and end-to-end qualification.

## 2. Product goals and non-goals

### 2.1 Goals

1. One framework facade, one supported boot contract and one supported application development experience.
2. A modular monolithic application architecture with in-process module composition by default.
3. A typed, governed object model for application modules, nodes, providers, operations, runtime generations, authority and evidence.
4. Deterministic dependency injection, composition validation, startup, activation, reload, drain and shutdown.
5. Consistent identity, authorization, tenancy, ownership, policy, audit and key lifecycle semantics.
6. Reliable transactional data access, job execution, event delivery, workflow recovery and idempotency.
7. Qualified database and infrastructure adapters without leaking vendor-specific behavior into domain contracts.
8. Versioned, permissioned extension interfaces, including sandboxed WASM where appropriate.
9. A secure release, installation, upgrade, rollback and recovery lifecycle.
10. Enterprise developer tooling, operational observability, testing and documentation.
11. Evidence-backed production qualification with explicit pass, fail, not-run and blocked states.

### 2.2 Non-goals

- Maximizing crate count, line count, abstraction count or inheritance depth.
- Recreating a Java/C++ class hierarchy in Rust.
- Microservices as the default deployment model.
- A custom replacement for every mature external system where a well-defined adapter is safer.
- Runtime reflection or arbitrary dynamic loading as the default extension mechanism.
- Claiming ISO certification, SOC 2 attestation, PCI compliance or production readiness based only on source code or documentation.
- Enabling MySQL tenant runtime before its tenant authority and transaction semantics are independently qualified.
- Claiming no-rebuild behavior without proof from artifact loading, process traces, compatibility and crash recovery.

## 3. Architecture constitution

The following principles are mandatory once ratified.

### 3.1 One public surface

- `framework/keel` is the only default application-facing Cargo dependency.
- Public API exports are deliberate, versioned, documented and covered by compatibility tests.
- Internal crates are private by default. Any exception requires a public-surface decision, API owner, compatibility policy and migration plan.
- Generated applications compile using the facade alone and do not import implementation crates.
- The facade orchestrates; it must not reimplement underlying capabilities or become a second business-logic owner.

### 3.2 Modular monolith first

- Internal modules communicate through typed in-process contracts and direct application services by default.
- A network protocol is introduced only for a real process, trust, failure, scaling or deployment boundary.
- Internal module calls must not require HTTP/gRPC, service discovery or distributed transactions merely to cross a source-package boundary.
- Modules must have clear ownership, public contracts, lifecycle, failure semantics and tests.
- A module can be independently testable without being independently deployable.

### 3.3 Ports and adapters

- Domain and application contracts own ports.
- Infrastructure adapters implement those ports.
- Domain types cannot import database drivers, Redis clients, cloud SDKs, HTTP clients or provider-specific error types.
- Vendor-specific capabilities that cannot be expressed portably are exposed as explicitly named optional capabilities, not silently flattened into a lowest-common-denominator API.
- The composition root is the only place allowed to connect concrete implementations to application ports.

### 3.4 Explicit authority

- Identity proof is different from a principal identifier.
- Authentication is different from authorization.
- Tenant selection is different from tenant authorization.
- A registered module is different from an admitted module.
- A signed artifact is different from a currently authorized deployment.
- A lease ID is different from a current, verified lease.
- A database pool is not an authorization boundary.
- IDs, public structs, trait methods and registry membership do not create authority by themselves.

### 3.5 Fail closed at trust boundaries

Unknown, expired, revoked, stale, malformed, incompatible, ambiguous or unverifiable authority is rejected. Mandatory policy unavailability must not silently downgrade to allow. Degraded operation is permitted only where an explicit policy defines safe read-only or bounded behavior.

### 3.6 Evidence and provenance

Evidence records must bind to the exact source revision/digest, toolchain, feature set, command, environment, dependencies, fixture set, result and artifact digest. Any relevant source, policy, schema or toolchain change invalidates affected evidence. `NOT_RUN` is not a pass. Static source guards are not substitutes for native runtime tests.

### 3.7 No speculative abstractions

Every new node, trait, provider, registry, graph, plugin, runtime, service or package must have:

- a concrete use case;
- a defined owner;
- an authoritative source of truth;
- an explicit lifecycle;
- a failure and recovery model;
- observable outcomes;
- contract and adversarial tests;
- a retirement or migration policy.

## 4. Target logical architecture

```text
Product application
      |
      v
framework/keel  [single supported developer facade]
      |
      v
Application composition root
  - configuration and feature resolution
  - typed dependency graph compilation
  - route/command/query/event/job binding
  - middleware and policy composition
  - lifecycle and generation publication
      |
      +------------------------------+
      |                              |
      v                              v
Domain / application modules     Cross-cutting authorities
  - aggregates and entities         - identity and authentication
  - use cases and transactions      - authorization and policy
  - commands and queries             - tenancy and ownership
  - domain events                   - key and integrity services
  - workflows and jobs              - audit and risk controls
      |                              |
      +---------------+--------------+
                      |
                      v
             Owned ports/contracts
                      |
      +---------------+-------------------+
      |               |                   |
      v               v                   v
   PostgreSQL       MySQL             External adapters
   / PostGIS        (separate          Redis, object storage,
   reference        qualification)    mail, messaging, AI, MCP,
   target                              payment, search, identity

Separate authority/trust domains:
  Control plane: desired state, fleet coordination, activation, policy publication
  Serving plane: request admission, generation pinning, business execution
  Build/release: build isolation, provenance, signing, qualification, publication
  Governance: ownership, ADRs, exceptions, risk acceptance, evidence ledger
```

This is the logical architecture. A single-node deployment may host multiple modules in one process. Production may run replicas or a worker-only process role using the same artifact and contracts. Control-plane authority must not be smuggled into request handlers or ordinary tenant data-plane pools.

## 5. Logical module architecture and ownership

The exact Cargo package assignment must be ratified in the package-ownership register. The following is the intended responsibility map for the existing nine umbrella packages.

| Umbrella package | Intended responsibility | Must not become |
|---|---|---|
| `kernel` | Stable primitives, IDs, errors, clock/time abstractions, foundational typed values | A dependency container or infrastructure facade |
| `runtime` | Host lifecycle, generation, execution engine, admission, dispatch and worker runtime | Business-domain owner or release signing authority |
| `platform-services` | Reusable platform capabilities with explicit service contracts | An unbounded miscellaneous crate |
| `application` | Application composition, use cases, domain integration and ports | A dependency on concrete infrastructure adapters |
| `build` | Build plans, compile/package orchestration, reproducible build inputs and evidence hooks | A trusted signer merely because it builds artifacts |
| `control` | Desired state, deployment/fleet coordination, governance APIs and control-plane authority | Per-request application data-plane execution |
| `release` | Release policy, artifact verification, provenance, rollout metadata and promotion | Raw application business logic or direct private-key exposure |
| `adapters` | Concrete database, cache, messaging, storage, mail and external-system implementations | Domain policy or implicit identity authority |
| `testkit` | Reusable fixtures, contract harnesses, deterministic clocks, fake providers and test utilities | Production runtime dependencies |

Existing `platform/`, `adapters/`, `tooling/` and other stepping-stone crates should be assigned to canonical owners and gradually migrated or retained as private implementation packages. No bulk merge is approved. No package is deleted until the deletion gate is satisfied.

### 5.1 Package register requirements

Every package needs:
- canonical name and path;
- accountable owner and backup reviewer;
- layer and bounded-context assignment;
- public/private classification;
- allowed inbound/outbound dependency classes;
- feature and platform support;
- data/security ownership;
- migration/retirement state;
- CI and qualification owner;
- documentation entry and runbook where operationally relevant.

### 5.2 Dependency policy

- The Rust package graph must obey a reviewed directed acyclic architecture graph where applicable.
- Domain/application code must not depend upward on adapters, deployment tooling or host implementations.
- Adapter-to-control-plane dependencies must be eliminated through owned downward contracts where feasible.
- Workspace membership must be explicit and governed.
- Dependency additions require license, maintenance, vulnerability, feature and transitive-tree review.
- Feature combinations must be tested; no feature can silently bypass an authorization boundary.
- Cycles in the source dependency graph, composition graph and runtime authority graph are distinct findings and must be handled separately.

## 6. Unified object, node and graph model

The framework needs one consistent vocabulary but must not collapse unrelated authorities into one generic registry.

### 6.1 Node families

| Family | Examples | Authority/source of truth |
|---|---|---|
| Source | Workspace package, feature, public API, contract crate | Cargo manifests and package ownership register |
| Application composition | Application, module, provider, route, middleware, command, query, handler | Validated application manifest and composition compiler |
| Domain/data | Aggregate, entity, value object, repository port, migration, schema version, outbox/inbox | Domain contracts and migration registry |
| Runtime | Host, process, node, runtime generation, worker, queue, lease, scheduler occurrence | Runtime/control protocol and durable store |
| Security | Principal, credential, key, grant, policy, tenant scope, trust root, revocation | Identity/security authority |
| Extension | Extension, module artifact, WASM component, host capability, ABI, sandbox profile | Extension admission and activation protocol |
| Infrastructure | Database/cache/storage/network adapter, KMS provider | Adapter contract and qualification registry |
| Release | Build, SBOM, provenance, signature, release manifest, deployment | Build/release authority |
| Governance | ADR, owner assignment, exception, finding, approval, risk acceptance | Authorized maintainer/reviewer decision |
| Evidence | Test, qualification run, evidence artifact, SLO, incident, recovery exercise | Evidence pipeline and provenance |

A node identifier identifies a record; it does not confer authority. A `PrincipalId` is not a verified principal, a `KeyId` is not a trusted key and an `ExtensionId` is not an admitted extension.

### 6.2 Three separate graphs

1. **Source dependency graph:** compile-time package, module, feature and target dependencies. Cargo metadata and architecture policy are authoritative.
2. **Application composition graph:** modules, providers, routes, handlers, middleware, schemas and declared capabilities assembled for one application.
3. **Runtime authority/evidence graph:** principals, grants, keys, artifacts, generations, nodes, leases, attestations and qualification dependencies.

Do not represent these three as one generic graph or infer authority from an edge. Every edge type needs explicit semantics, validation and evidence.

### 6.3 Composition graph compilation

Before application activation:
1. Discover manifests under an operator-approved root.
2. Apply path, symlink, size, nesting and parser limits.
3. Parse strict versioned schema; reject unknown critical fields.
4. Resolve IDs, versions, capabilities, providers and declared dependencies.
5. Detect missing references, duplicates, invalid cycles and incompatible versions.
6. Validate security, tenant scope, route ownership and extension grants.
7. Validate required artifacts and evidence.
8. Produce deterministic graph digest and immutable execution plan.
9. Initialize providers in dependency order.
10. Roll back partially initialized providers in reverse order on failure.
11. Bind exact handler closure and verify no required handler is missing or extra.
12. Publish a new immutable runtime generation atomically.
13. Retain the prior generation until its requests/jobs drain or are fenced.

No partially initialized graph becomes active. An empty or invalid graph cannot silently become a permissive application.

## 7. Type system, inheritance, polymorphism and DI

### 7.1 Rust-native inheritance model

Rust does not provide class inheritance. KELSON must use explicit, statically reviewable mechanisms:

- trait composition and supertraits for capability contracts;
- generics and associated types for compile-time specialization;
- enums for bounded variants and state machines;
- trait objects only where runtime selection is required;
- composition/delegation for reusable behavior;
- sealed traits/types for security-sensitive construction;
- newtypes for identity, tenant, version, generation, permission and other non-interchangeable values.

No business authorization decision may depend on unchecked `Any`, stringly typed type names, arbitrary downcasts or runtime reflection.

### 7.2 Polymorphism contract

- Static dispatch is preferred for hot paths and compile-time-known implementations.
- Dynamic dispatch is acceptable at well-defined adapter/plugin boundaries.
- Implementations must pass the same contract suite.
- Behavior differences must be explicit capability declarations, not hidden implementation assumptions.
- Required capabilities fail at composition/startup if unavailable.
- Optional capabilities have documented degradation semantics.

### 7.3 Dependency injection

- Constructor injection is the default.
- No hidden process-global service locator.
- Lifetimes are explicit: framework, application, tenant, request, transaction, job/operation and extension invocation.
- A shorter-lived object cannot be retained by a longer-lived singleton without a safe lease/handle design.
- Dependency cycles are rejected before startup.
- Resolution must be deterministic and scope-aware.
- Secrets and authority-bearing handles are supplied only by dedicated trusted providers.
- No late mutation of the active registry/graph.

## 8. Lifecycle, runtime and no-rebuild architecture

### 8.1 Unified lifecycle

A managed component lifecycle must define:
- discovery and validation;
- dependency resolution;
- construction and configuration;
- initialization and readiness;
- activation;
- admission and operation leases;
- draining;
- cancellation/deadline propagation;
- shutdown and resource release;
- crash recovery and restart;
- quarantine/revocation where applicable.

The state machine is type-specific. A provider, database migration, signing key, runtime generation and tenant worker do not share identical transitions just because they share lifecycle vocabulary.

### 8.2 Runtime generation rules

- Candidate generations are built and validated without mutating the active generation.
- Activation is atomic and fenced against stale supervisors.
- Every request, transaction and job pins a generation for its bounded lifetime.
- New work cannot enter a draining generation.
- Existing work drains within a declared deadline or is cancelled/fenced.
- Rollback targets a verified prior artifact/generation, not an arbitrary mutable directory.
- Generation state and activation receipts survive process restart.

### 8.3 No-rebuild claims

No-rebuild means that a supported change can be activated without rebuilding/relinking the host binary under a documented compatibility contract. It does not mean every Rust code change is hot-reloadable.

The supported dynamic surface should use versioned WASM components or another explicitly qualified module artifact format. Native host changes still require a new host release unless a separately reviewed mechanism proves otherwise.

Acceptance evidence must include:
- exact host binary digest unchanged;
- exact extension artifact digest and signature;
- ABI/import compatibility result;
- process/build/linker trace proving no host rebuild occurred;
- runtime generation before/after evidence;
- crash during staging and activation;
- restart recovery;
- rollback and revocation;
- in-flight request/job behavior;
- resource leak and memory growth checks.

## 9. Data architecture and multi-tenancy

### 9.1 Canonical persistence contracts

The application-facing data layer must expose explicit contracts for:
- repository/read model;
- transaction/unit of work;
- migrations and schema versions;
- transactional outbox and inbox;
- idempotency and deduplication;
- durable jobs and workflow checkpoints;
- object/file storage;
- caching and invalidation;
- query pagination, concurrency and consistency semantics.

Contracts must state isolation, atomicity, retry, ordering, idempotency, error and cancellation behavior.

### 9.2 Database adapter policy

- PostgreSQL is the reference implementation to qualify first for the high-assurance tenant runtime path.
- MySQL is a separately qualified implementation, not an automatic consequence of sharing a trait.
- The common contract must not hide semantic differences in isolation, locking, transaction boundaries, JSON, generated columns, migrations or concurrency behavior.
- Vendor-specific advanced features are expressed through explicit optional capabilities.
- A feature/engine matrix records supported, unsupported and degraded behavior.
- Unsupported combinations fail during configuration/boot, not after data mutation begins.

### 9.3 Tenant isolation

Required hierarchy and model:

`Platform -> Tenant -> Facility/Clinic/Branch -> Department -> User`

This hierarchy is a scoping model, not an automatic privilege inheritance model.

- Every protected request/operation has a verified principal and explicit tenant scope.
- Tenant scope is derived from trusted membership/authorization, not raw client input.
- Parent-to-child visibility and delegated administration are policy-defined, never implied by hierarchy alone.
- Tenant-bound repositories and transactions must not expose raw cross-tenant pools to application handlers.
- PostgreSQL RLS, database roles, session identity and transaction scope are defense-in-depth; application authorization remains required.
- MySQL isolation strategy (tenant schema/database or another explicitly qualified design) must be threat-modelled, including pool reuse and session reset behavior.
- Tenant data, caches, object storage, search, events, audit and jobs all need equivalent isolation tests.

### 9.4 Transaction and messaging integrity

- Business state and outbox intent are committed atomically where events are emitted.
- Consumers use durable inbox/deduplication and idempotent handlers.
- No dual write across independent stores without a recovery protocol.
- Uncertain commit outcomes are reconciled using durable operation identifiers/receipts.
- Retry policies distinguish safe retry, idempotent replay and unknown result.
- Database time, lease expiry, fencing and transaction lock order are explicit.

### 9.5 Migration safety

Use expand -> migrate/backfill -> verify -> contract:
- migrations are immutable once published;
- deploy is backward-compatible across rolling application versions;
- backfills are resumable and bounded;
- schema and application compatibility ranges are recorded;
- preflight checks verify locks, capacity and permissions;
- failed migrations have a defined forward-repair or rollback strategy;
- destructive contraction occurs only after every deployed consumer is compatible;
- backup/restore is tested against real database versions and data volumes.

## 10. Security and identity architecture

Security is cross-cutting and must be implemented in every phase.

### 10.1 Identity

- Authentication adapters produce an untrusted credential/context envelope.
- A trusted verifier checks signature, issuer, audience, validity, key status, replay and required claims.
- Only trusted issuance code can create opaque verified-principal values.
- A caller cannot construct/deserialize a trusted principal from untrusted JSON or route parameters.
- Principal validity and membership are rechecked at required operation boundaries.
- Credential lifecycle includes enrollment, rotation, revocation, recovery and audit.

### 10.2 Authorization

- Default deny.
- Policy decisions include subject, action, resource, tenant, ownership, environment, risk and delegation context as required.
- RBAC, ABAC and relationship-based checks may be combined, but policy semantics are explicit and explainable.
- Policy changes are versioned, testable and observable.
- Permission caching has explicit validity, invalidation and revocation behavior.
- Privileged operations use scoped, expiring, auditable grants and step-up/dual-control where appropriate.

### 10.3 Zero-trust execution authority

- Jobs/workflows carry signed or authority-bound execution context, attempt, claim, scope, deadline and generation.
- Workers revalidate the durable claim and tenant authority before protected side effects.
- Leases are fenced using monotonically advancing durable generations/epochs.
- A stale process cannot renew authority, commit protected mutations or publish a new runtime generation.
- Egress, secrets and filesystem access are capability-mediated and bounded.
- No ambient credentials or unrestricted host capabilities are supplied to extensions.

### 10.4 Cryptography and keys

- One canonical implementation/provider per cryptographic primitive and suite.
- Key roles, algorithms, validity, purpose, tenant scope, rotation and revocation are explicit.
- Private keys are held in appropriate protected key storage/HSM/KMS where the threat model requires it; they are not copied into ordinary application config or build steps.
- Key compromise procedures include emergency revoke, trust-root update, artifact re-evaluation and recovery.
- Anti-rollback sequence state is durable and atomically advanced with activation.
- Cryptographic agility is explicit; do not accept arbitrary algorithm downgrades.

## 11. Module and extension ecosystem

- Internal modules and third-party extensions use versioned manifests and contracts.
- Extension capabilities are declared and least-privilege.
- WASM guest modules receive only explicit imports; host secrets and raw database connections are never passed through ambient access.
- CPU/fuel, memory, table growth, execution time, output size, concurrency, file and network access are bounded.
- ABI, host API and schema compatibility are checked before activation.
- Signed artifacts are checked against trust, revocation, tenant/application policy and current deployment authority.
- Activation creates a new immutable generation; rollback restores a verified prior generation.
- Native dynamic library loading is not enabled as an equivalent to WASM without a separate threat model and qualification program.
- An extension marketplace/catalog is not a prerequisite for a secure module system; first qualify local/private distribution and revocation.

## 12. Control plane, nodes and deployment

### 12.1 Control plane responsibilities

- desired state and configuration publication;
- fleet/node enrollment and identity;
- deployment scheduling and activation authorization;
- signed artifact references and release policy;
- policy and capability distribution;
- supervisor leases, fencing and generation coordination;
- audit, reconciliation and operator recovery.

### 12.2 Serving plane responsibilities

- request admission and context verification;
- composition generation selection;
- in-process use-case execution;
- tenant-bound data access;
- bounded jobs/operations;
- audit and telemetry emission.

The serving plane must not acquire control-plane privileges merely because both share a binary or repository.

### 12.3 Node model

A node is a typed runtime/deployment participant with stable identity, ownership, trust state, capabilities, health, version, fencing generation and lifecycle. Its ID is not proof of identity. Enrollment and attestation establish identity; policy establishes authority.

Node lifecycle must include proposed, enrolled, verified, ready, active, draining, quarantined, revoked and retired states as appropriate, with type-specific transitions and audit evidence.

### 12.4 Deployment modes

1. **Single-process monolith:** one process hosts the application, runtime and in-process modules; external durable services remain external.
2. **Replicated monolith:** identical application artifact deployed as multiple replicas, using shared durable state, idempotency and leader/fencing protocols where needed.
3. **Worker role:** same governed binary/artifact launched with a restricted role profile to run background work; no extra application architecture or ad hoc plugin API.
4. **Control-plane role:** separately operated when trust or availability isolation requires it.
5. **Extension host/guest:** isolated execution boundary for untrusted or independently versioned code.

All roles must use compatible versioned contracts and signed deployment policy. Do not split a module into a network service solely because it has its own Cargo crate.

## 13. API, compatibility and configuration governance

- Public surface is allowlisted from the facade; private modules are not accidentally re-exported.
- Semantic versioning policy defines breaking, additive and behavioral changes.
- Generated application projects are tested against supported facade versions.
- Configuration has schema, source, precedence, validation, secrets handling and reload semantics.
- Production configuration never accepts unsafe development defaults.
- Unknown security-critical configuration keys are rejected.
- Tenant configuration cannot override platform security policy.
- Feature flags are typed, owned, auditable and evaluated consistently; emergency kill switches have explicit authorization and audit behavior.
- API, event, manifest, database schema and WASM ABI compatibility are tested independently.
- Deprecations have a published window, telemetry and removal criterion.

## 14. Observability, reliability and operations

### 14.1 Observability

- Unified structured logs, metrics, traces and audit records.
- OpenTelemetry semantic conventions for common attributes and operations.
- Correlation across request, transaction, event, job, workflow, deployment and runtime generation.
- Trace/log propagation must not leak credentials, raw tokens, private keys or sensitive payloads.
- Tenant and principal labels must follow cardinality and privacy controls; avoid high-cardinality metric labels.
- Audit records are separate from debug logs and have integrity, retention and access controls.

### 14.2 Reliability

- Explicit timeouts, bounded queues, backpressure, bulkheads and concurrency budgets.
- Deadlines propagate across internal and external operations.
- Retries are bounded, jittered and idempotency-aware.
- Cancellation and shutdown are cooperative and bounded.
- Critical operations have idempotent recovery or explicit manual intervention workflows.
- Database and external provider outages have defined degraded behavior.
- No unbounded in-memory queue may be the only durable record of required work.

### 14.3 SLOs and recovery

Each service profile must define:
- availability SLI/SLO and measurement window;
- request latency percentiles and error budgets;
- background job age/lag and success SLO;
- durability and data-loss tolerance;
- RPO and RTO by data criticality;
- restore time and backup verification;
- failover detection and recovery procedures;
- capacity limits and overload behavior.

Do not invent one global 99.99% target. Define measured product-specific objectives, test them under a representative load and obtain an owner-approved error budget.

### 14.4 Operations

Required runbooks: install, configure, upgrade, rollback, rotate/revoke keys, migrate database, drain node, restore backup, fail over, quarantine extension, recover uncertain commit, investigate tenant isolation failure, respond to compromise and collect forensic evidence.

## 15. SDLC, build, release and supply-chain architecture

The SDLC is a controlled evidence pipeline, not just a CI workflow.

### 15.1 Required pipeline

1. Requirement and risk record.
2. Architecture/design decision and threat model.
3. Source review and ownership approval.
4. Formatting, lint, dependency and policy checks.
5. Unit, contract and property-based tests.
6. Native compile/test by supported feature/target matrix.
7. Database migration, RLS and integration tests.
8. Adversarial, fuzz, fault-injection and concurrency tests.
9. Performance/load/capacity tests for changed hot paths.
10. SBOM, license and vulnerability analysis.
11. Reproducible or controlled release build.
12. Provenance and artifact digest generation.
13. Artifact signing and policy verification.
14. Deployment canary/rollout with automated health checks.
15. Post-deploy validation and retained evidence.

### 15.2 Build and release rules

- Pin Rust toolchain, dependencies, build environment and relevant system tools.
- Build from a clean, known source revision.
- Avoid mutable release inputs and unreviewed build scripts.
- Separate build credentials from artifact-signing credentials.
- Generate SBOM and build provenance for each release artifact.
- Verify signatures, provenance, digest, compatibility and revocation before installation/activation.
- Preserve immutable release artifacts and evidence.
- Support staged rollout, health-based pause, rollback and recovery.
- Qualify installers/upgraders/repair/rollback on supported OS and architectures.
- SLSA Build L2 is a sensible baseline target; progress toward L3 only when the selected build platform and isolation controls can satisfy its requirements. Do not claim a level based on a YAML file alone.

## 16. Enterprise standards and control mapping

These are engineering/security alignment targets. They are not claims that KELSON is certified or audited.

| Standard/framework | Use in KELSON | Engineering evidence |
|---|---|---|
| OWASP ASVS 5.0.0 | Application and API security verification baseline | Requirement-to-test mapping, secure design review, negative tests and independent verification |
| NIST SP 800-218 SSDF 1.1 | Secure SDLC practices | Secure development environments, source review, build provenance, vulnerability handling, release controls |
| SLSA v1.2 | Source/build provenance and supply-chain assurance | Attestations, trusted builder, artifact digest, verification and build isolation |
| ISO/IEC 27001:2022 + Amd 1:2024 | Organizational ISMS and risk management alignment | Asset/risk register, access control, supplier management, incident response, audit and continual improvement |
| AICPA Trust Services Criteria 2017 with 2022 points of focus | SOC 2 readiness where a service organization needs external assurance | Control design, evidence of operation, system description, access/change/availability monitoring |
| ISO 22301:2019 + Amd 1:2024 | Business continuity and resilience | BIA, continuity plans, RTO/RPO, backup restore, failover and exercise evidence |
| OpenTelemetry semantic conventions | Interoperable telemetry | Trace, metric, log naming, propagation, redaction and exporter conformance |
| PCI DSS v4.0.1 | Only where cardholder data environment/payment scope applies | Scope segmentation, protection of account data, access, logging and qualified assessment |

NIST SP 800-218 Rev. 1 / SSDF 1.2 was listed as a draft in the NIST publication record dated 17 December 2025 when checked for this plan; track it for future adoption, but use the final SP 800-218 v1.1 as the currently finalized baseline until the revision is finalized. The standards register must be reviewed at each major release and at least annually.

Compliance is a system and organizational program. A software framework alone cannot make its operator ISO-certified or SOC 2-attested.

## 17. Master implementation roadmap

This is the order of architectural work. Existing KF/RF milestone IDs stay intact and are mapped into these workstreams; they are not replaced with new numbering.

### Wave 0 — Baseline protection and canonical audit

**Purpose:** establish an immutable, reproducible baseline before restructuring.

Work:
- use the canonical Git checkout, not only a ZIP archive;
- record commit, branch, dirty state, source digests, toolchain and feature matrix;
- run `cargo metadata --locked`, `cargo fmt --all -- --check`, workspace checks, Python suite and existing static guards;
- enumerate every package, target, feature, API, migration, registry, binary, adapter, example and documentation set;
- classify current evidence as source-present, static, unit, integration, adversarial, chaos, performance or production-qualified;
- map KF00–KF23 and RF01–RF18 requirements to source, tests, owner, status and blocker;
- preserve archive and forensic reports; do not delete files.

Exit: repeatable inventory, exact baseline fingerprint, no unreviewed deletion, evidence ledger and risk register.

### Wave 1 — Ratify One Framework architecture and governance

Work:
- review and ratify/amend ADR-P0-01;
- appoint architecture decision owners and package owners;
- approve package ownership register, public/private surface, layer map and dependency policy;
- define support policy for OS, architecture, database versions, Rust toolchain and extension ABI;
- identify authoritative registries; prohibit duplicate ownership registries;
- classify each package as canonical, internal implementation, adapter, tooling, fixture, example, generated, deprecated or unresolved;
- close governance warnings through owner-backed decisions, not mass exception.

Exit: signed architecture constitution; every package has an owner and disposition; no unresolved critical dependency blocker; documented deprecation/migration policies.

### Wave 2 — Kernel, contracts and typed object model

Work:
- converge stable ID, error, clock, context, deadline, digest, tenant and version types;
- define typed node families and graph edge vocabulary;
- define contract versioning and schema evolution;
- remove duplicate contract ownership through compatible port inversion;
- seal security-sensitive type constructors;
- make canonical serialization and deterministic digests testable;
- define state machines by domain type rather than one universal string status.

Exit: one authoritative type per shared concept; no forgeable authority values; compile-time and schema conformance gates pass.

### Wave 3 — Composition root, DI and application lifecycle

Work:
- make the facade the supported boot/configuration entry;
- implement deterministic composition discovery and graph compilation;
- validate missing/duplicate providers, dependency cycles, scopes, capabilities and versions;
- formalize framework/application/tenant/request/transaction/job lifetimes;
- implement ordered initialization and reverse shutdown;
- publish immutable generation snapshots;
- define route, command, query, event and job handler registration from the same typed plan;
- add host-owned graceful shutdown, drain and startup rollback.

Exit: clean generated consumer compiles with facade alone; application boots with one composition API; invalid graph cannot activate; no partial boot leak; integration tests prove ordering and teardown.

### Wave 4 — Identity, authorization, tenancy and zero-trust authority

Work:
- complete unforgeable verified-principal issuance;
- unify authentication, memberships, delegation, policy evaluation and audit contracts;
- define tenant hierarchy and explicit cross-tenant/parent-child permission rules;
- enforce default-deny authorization for routes, use cases, jobs, extensions and data resources;
- close grant validity, revocation, step-up, replay and cache invalidation;
- bind execution context to tenant, principal, deadline, generation and capability;
- complete key lifecycle, revocation and recovery;
- perform threat-model-led adversarial testing.

Exit: forged identity, stale/revoked grants, replay, tenant substitution, privilege escalation and stale process attacks are rejected across all protected entry paths.

### Wave 5 — Canonical data layer and database qualification

Work:
- establish canonical repository/UoW/transaction/outbox/inbox/idempotency contracts;
- finish PostgreSQL migration, RLS, transaction/fencing and protected-write enforcement;
- integrate every handler with the approved tenant-bound transaction capability;
- qualify migrations, crash recovery, uncertain commits, deadlocks, lock ordering and concurrent operations;
- implement MySQL as a separate explicit adapter profile and close its authority-channel problem before enabling tenant runtime;
- unify tenant scope across DB, cache, object storage, search, queues, events, read models and audit.

Exit: live PostgreSQL integration/adversarial tests pass; MySQL receives equivalent independent qualification before being marked supported; no protected write bypass; restore and migration tests pass.

### Wave 6 — Runtime, workers, events, workflow and scheduling

Work:
- converge runtime lifecycle, supervisor, lease, fencing and generation concepts;
- close durable worker lifecycle and bounded admission;
- integrate durable scheduler occurrences, workflow checkpointing and saga recovery;
- establish transactional outbox and durable inbox semantics;
- test duplicate delivery, uncertain commit, partition, crash, stale worker and failover;
- define graceful drain, cancellation and bounded shutdown;
- integrate handler inventory and authorization with actual worker startup, not only interface contracts.

Exit: real multi-process PostgreSQL tests prove exclusive claims, ordering, fencing, idempotency, crash recovery and no duplicate business side effects.

### Wave 7 — Module, extension and no-rebuild system

Work:
- define stable versioned WASM ABI/host contract;
- define capability manifests and least-privilege grants;
- enforce runtime quotas and deny ambient host access;
- build extension artifact verification and revocation;
- implement candidate staging, validation, atomic activation and generation pinning;
- test compatibility windows and rollback;
- prove no-rebuild using real host/artifact/process evidence.

Exit: revoked, tampered, incompatible or over-privileged extensions cannot activate; upgrade/reload/rollback/crash tests pass; host binary remains unchanged in qualified no-rebuild scenarios.

### Wave 8 — Control plane, nodes and deployment fleet

Work:
- establish node identity/enrollment and attestation;
- implement desired state and reconciliation;
- implement deployment activation, fencing and stale-node rejection;
- define single-node, replicated monolith, worker role and control-plane role deployment profiles;
- qualify network partitions, split brain, leader failover and rollout recovery;
- ensure serving-plane privileges remain narrower than control-plane privileges.

Exit: fleet state converges safely; stale nodes cannot activate or mutate; multi-replica lifecycle and failure tests pass.

### Wave 9 — Release engineering and supply chain

Work:
- pin toolchain and builder inputs;
- secure CI runner and build isolation;
- generate SBOM, digest and provenance;
- sign artifacts from protected authority separate from build steps;
- verify release manifest, provenance, digest, key state and compatibility;
- qualify installers, upgrades, repair, rollback, config migration and database migration;
- add release promotion, canary, pause and rollback procedures.

Exit: reproducible/controlled release pipeline emits verifiable immutable artifacts with evidence; install/upgrade/rollback verified on supported platform matrix.

### Wave 10 — Developer experience and application onboarding

Work:
- one CLI for create, develop, test, lint, check, migrate, package, inspect, deploy and diagnose;
- official templates use only the public facade;
- consistent configuration, secrets, environment and feature profiles;
- route/command/job/module diagnostics;
- local PostgreSQL and dependency test harnesses;
- contract testing and extension development SDK;
- examples for minimal, modular business, multi-tenant and enterprise applications.

Exit: a new developer can create, run, test, package and document an application using the published guide and facade without accessing private crates.

### Wave 11 — Documentation, operations and supportability

Work:
- architecture reference and package ownership catalogue;
- developer guide, API reference, module/extension guide and migration guide;
- operator guide, install/upgrade/rollback/runbooks and incident response;
- database administration, backup/restore and failover guides;
- threat model, security controls and compliance evidence crosswalk;
- troubleshooting catalogue and known limitations;
- generated API/schema references checked in CI;
- every capability page links to implementation, tests and operational procedures.

Exit: an independent engineering/operations team can build, deploy, monitor, upgrade, troubleshoot and recover a reference production application from documentation.

### Wave 12 — Full production qualification and release approval

Run the full gates in Section 19 against the exact release candidate. Obtain independent architecture, security, database, reliability, performance, operations and release approvals. A production readiness decision must include known limitations and risk acceptances; no gate can be passed by prose alone.

## 18. Per-change engineering protocol

Every implementation slice follows this sequence:

1. State the requirement, user-visible behavior and failure semantics.
2. Identify the canonical owner and source of truth.
3. Inspect current implementation and its consumers before changing it.
4. Map source, composition, runtime-authority, data and evidence graph impact.
5. Define threat model and compatibility impact.
6. Define measurable acceptance criteria before implementation.
7. Implement the narrowest end-to-end vertical slice.
8. Add positive, negative, adversarial, concurrency and fault-injection tests as applicable.
9. Run formatter, compiler, unit, integration and relevant conformance gates.
10. Record exact commands, versions, commit, environment and result.
11. Update documentation, migration instructions, telemetry and runbooks.
12. Migrate consumers and remove old paths only after proof of no consumers and owner approval.
13. Re-run affected regression and qualification suites.
14. Update the KF/RF traceability ledger without overwriting historical evidence.

Do not create a new increment whose only output is a trait/interface and source-text guard when the requirement calls for a working runtime integration.

## 19. Production acceptance gates

A release is not production-ready until all mandatory gates pass for the exact candidate.

| Gate | Qualification | Minimum evidence |
|---|---|---|
| G0 Product/requirements | Supported use cases, risks, constraints and support matrix | Approved requirements, threat/risk register, SLO and support policy |
| G1 Architecture | Module ownership, dependency direction, public API and graph validity | Ratified ADRs, package owners, compiler-resolved graph and zero unapproved critical violations |
| G2 Build | Reproducible/controlled build, supported feature/target matrix | Locked dependencies, clean build logs, warnings policy and artifact digests |
| G3 Functional | Unit, contract, integration and consumer-project behavior | Native passing tests, conformance and generated consumer build |
| G4 Security | ASVS mapping, threat-model controls, identity, authorization, tenancy and secrets | Adversarial tests, security scan review, pen-test findings and approved residual risks |
| G5 Data | Transactionality, isolation, migration, backup and recovery | Live DB integration, RLS/permissions, concurrency, restore and upgrade tests |
| G6 Reliability | Restart, failover, overload, cancellation and recovery | Fault/chaos test records, RTO/RPO results and recovery exercises |
| G7 Performance | Representative load, capacity and regression budgets | Reproducible benchmarks, p50/p95/p99, saturation behavior and capacity model |
| G8 Supply chain | SBOM, provenance, signatures, dependency policy and revocation | Verifiable attestations, immutable artifacts and trusted build evidence |
| G9 Operations | Monitoring, alerting, incident response, runbooks and support ownership | Dashboards, SLOs, tested runbooks, escalation and on-call ownership |
| G10 Documentation/compatibility | Developer/operator documentation, versioning and upgrade behavior | Clean consumer, docs validation, compatibility and migration evidence |
| G11 Approval | Independent sign-off and risk acceptance | Named approvers, evidence index, release decision and rollback authorization |

### 19.1 Mandatory Rust gates

For each release candidate, in a clean pinned environment:

- `cargo metadata --locked --format-version 1`
- `cargo fmt --all -- --check`
- `cargo check --workspace --all-targets --locked` under each supported feature profile
- `cargo test --workspace --locked` under the declared CI feature matrix
- `cargo clippy --workspace --all-targets --locked -- -D warnings` or an explicitly approved warnings policy
- facade consumer build using only `keel`
- compile-fail tests for prohibited API/trait construction and dependency edges
- `cargo deny` or equivalent license/advisory/ban/source policy checks

The actual feature matrix must be finite and documented. Avoid the combinatorial explosion of testing every theoretically possible feature combination; test all supported profiles and pairwise/high-risk interactions.

### 19.2 Mandatory database gates

- Run migrations against clean and supported-upgrade databases.
- Verify least-privilege roles and forced tenant isolation.
- Test hostile tenant credentials and pool reuse/session reset.
- Test concurrent conflicting writes, lock order and isolation anomalies.
- Test uncertain commit, network break, retry and durable receipt reconciliation.
- Test outbox/inbox duplicate and ordering behavior.
- Test backup, point-in-time recovery and restore integrity.
- Test PostgreSQL and MySQL independently; shared trait compilation is insufficient.

### 19.3 Mandatory security gates

- Authentication bypass and forged-principal tests.
- Authorization matrix and object-level/tenant-level access tests.
- Cross-tenant IDOR and confused-deputy tests.
- Replay, expiry, revocation and stale-grant tests.
- CSRF/CORS/CSP/input validation/rate-limit/API abuse tests where applicable.
- SSRF, path traversal, archive bombs, deserialization and injection tests.
- Key rotation, key compromise, rollback and trust-root recovery.
- Extension sandbox escape, resource exhaustion and capability overreach tests.
- Secret scanning, dependency CVE review and SBOM validation.

### 19.4 Production status vocabulary

Use only explicit states:

- `SOURCE_PRESENT`
- `STATIC_PASS`
- `UNIT_PASS`
- `INTEGRATION_PASS`
- `ADVERSARIAL_PASS`
- `CHAOS_PASS`
- `PERFORMANCE_PASS`
- `OPERATIONAL_PASS`
- `PRODUCTION_QUALIFIED`
- `NOT_RUN`
- `BLOCKED`
- `FAILED`
- `RISK_ACCEPTED_WITH_EXPIRY`

A workstream is `PRODUCTION_QUALIFIED` only when all required gates for its risk profile are current and bound to the candidate. A whole product is not production-qualified because several subsystems are.

## 20. Proposed quantitative engineering targets

These are initial policy candidates requiring workload measurements and owner approval. They are not present-day performance claims.

- Zero unapproved architecture dependency violations.
- Zero public API leaks of internal implementation packages.
- Zero unbounded queues or unbounded retries on production paths.
- Zero known cross-tenant authorization bypasses; all tenant-boundary tests pass.
- Zero unverified artifacts admitted to production.
- 100% of production migrations have forward/rollback or forward-repair procedures and tested backups.
- 100% of critical use cases have explicit owner, tests, telemetry and runbook.
- Every production SLO has an SLI, measurement source, alert, owner and error-budget policy.
- Every accepted risk has an owner, rationale, compensating control, expiry/review date and evidence.
- Performance limits are set per workload based on baseline and capacity tests, not invented universal latency numbers.

## 21. Architecture and engineering risks

| Risk | Consequence | Required mitigation |
|---|---|---|
| Over-fragmented package topology | Cognitive and governance overhead | One facade, canonical package owners, retire only after dependency proof |
| Giant facade crate | Coupled changes and difficult qualification | Keep internal packages private but bounded and governed |
| Control-plane authority leaks into serving plane | Privilege escalation and tenant compromise | Separate credentials, contracts, processes and authority checks |
| Duplicate registries of modules/keys/packages/evidence | Split-brain and inconsistent state | One authoritative registry per domain; other views are projections |
| Generic lowest-common-denominator DB abstraction | Incorrect semantics and hidden runtime failures | Explicit capability matrix and per-engine conformance |
| Runtime mutation of active graph | Mixed versions and nondeterministic behavior | Immutable generations, pinning and atomic publication |
| Class-inheritance imitation | Fragile dispatch and runtime type unsafety | Rust-native traits, enums, generics and composition |
| No-rebuild overclaim | Unsafe or false hot reload | Artifact/process/ABI/rollback evidence |
| Static tests mistaken for runtime tests | False production confidence | Evidence state taxonomy and native/live qualification |
| Endless KF06 increment chain | Narrow optimization at expense of whole framework | Every increment mapped to master workstream and milestone dependency graph |
| Aggressive deletion/renaming | Lost behavior, history and references | Deletion gate, owner signoff, source/consumer/test proof and revert plan |
| Standards treated as checklists only | Paper compliance | Risk-linked controls, operating evidence and independent audit |

## 22. Definition of done for One Framework

KELSON can be called a unified production-capable framework only when all of these statements are proven for a supported release:

1. An application depends on the public `keel` facade alone.
2. The application composition graph is validated and immutable per runtime generation.
3. Module dependencies and lifecycle are deterministic and observable.
4. Identity and authority values cannot be forged through public constructors or untrusted deserialization.
5. Every protected operation enforces principal, tenant, policy, deadline and generation as required.
6. Every protected data mutation is performed through the authorized transaction path.
7. Database adapters pass independent engine-specific conformance and adversarial suites.
8. Jobs, workflows, events and schedules survive crashes and uncertain commits without duplicate business effects.
9. Extensions are versioned, sandboxed, capability-limited, signed, revocable and rollback-safe.
10. Build and release artifacts have verifiable provenance, SBOM and signatures.
11. Installation, configuration, upgrade, rollback, backup, restore and failover are tested.
12. Logs, metrics, traces and audit evidence correlate without leaking secrets.
13. SLOs and recovery objectives are measured under representative workloads.
14. Developers can scaffold, build, test, migrate and debug through the documented facade and CLI.
15. Every production capability has an accountable owner, documented contract, tests and operations guidance.
16. Architecture, security, database, reliability, performance and operations approvers sign the release evidence.

## 23. Immediate next execution sequence

Do not automatically begin another KF06 CONT increment. The immediate next work should be a whole-repository architecture reconciliation in the canonical checkout.

1. Re-run the forensic audit and Rust metadata/toolchain checks on the current branch.
2. Reconcile the existing architecture proposal and ADR-P0-01 with this plan; obtain decision-owner ratification.
3. Create the authoritative package ownership/canonicality register and map every existing Cargo package to one layer and one owner.
4. Reconcile all KF00–KF23 and RF01–RF18 work into the master dependency matrix, preserving historical evidence.
5. Resolve the most severe architectural blockers first: verified-principal authority, dependency direction, tenant data-plane enforcement, durable activation/runtime wiring and database qualification.
6. Execute one complete facade-to-domain-to-transaction-to-response vertical slice in the modular monolith.
7. Qualify the single-process monolith first, then multiple replicas and separate worker/control-plane roles.
8. Only after that baseline is stable, proceed to extension activation, no-rebuild, fleet and advanced distributed capabilities.

Each implementation increment must identify the exact master workstream and its dependency/acceptance gate. A security-only increment is acceptable when it closes a cross-cutting blocker, but it must not be mistaken for framework-wide progress.

## 24. Standards and references

- OWASP Application Security Verification Standard (ASVS) 5.0.0: https://asvs.owasp.org/ and https://owasp.org/projects/ASVS
- NIST SP 800-218, Secure Software Development Framework (SSDF) v1.1: https://csrc.nist.gov/pubs/sp/800/218/final
- NIST SSDF publication status, including draft revision history: https://csrc.nist.gov/Projects/ssdf/publications
- SLSA Specification v1.2: https://slsa.dev/spec/v1.2/ and build track: https://slsa.dev/spec/v1.2/build-track-basics
- ISO/IEC 27001:2022: https://www.iso.org/standard/27001
- ISO 22301:2019: https://www.iso.org/standard/75106.html
- AICPA Trust Services Criteria (2017, revised points of focus 2022): https://www.aicpa-cima.com/resources/download/2017-trust-services-criteria-with-revised-points-of-focus-2022
- OpenTelemetry semantic conventions: https://opentelemetry.io/docs/concepts/semantic-conventions/
- PCI SSC PCI DSS v4.0.1 document library: https://www.pcisecuritystandards.org/document_library/?class=pcidss&doc=pci_dss

**Final decision:** KELSON is one framework at the product and application architecture level, a modular monolith by default at runtime, and a governed multi-package codebase internally. Production readiness is a release qualification result, not a branding claim or a roadmap milestone.

# Part IV — V3 detailed no-rebuild, runtime, security and qualification addendum

> **Architecture mapping:** The former V3 Interface / Application-Domain / Infrastructure-Runtime three-layer model is intentionally not reproduced here. Its useful concerns are mapped as follows: interface and product domain concerns belong to V6 Layer 2 Application; reusable infrastructure, host, runtime and security enforcement belong to V6 Layer 1 Framework; only minimal stable primitives belong to V6 Layer 0 Kernel. The following V3.2+ material is retained for its detailed D0–D3, generation, ABI, activation, evidence and qualification requirements.

## V3.2. No-rebuild architecture — preserve, formalize and complete

### V3.2.1 Terminology that must not be conflated

KELSON must publish separate guarantees:

- **No host rebuild:** no recompilation/relinking of the KELSON serving host executable for the qualified change.
- **No process restart:** the existing serving process activates the new generation in-process.
- **No service interruption:** requests continue to be admitted successfully during the change within the declared SLO.
- **Fleet convergence:** every required serving node has either activated the desired generation or entered an explicitly defined degraded/quarantined state.
- **No guest artifact rebuild:** not implied. A new WASM component normally has to be compiled and packaged before delivery, even though the host is not rebuilt.
- **No database migration:** not implied. A data/schema contract may still require an expand/backfill/verify/contract migration.

A release may truthfully qualify for no host rebuild and no process restart while not qualifying for zero downtime or fleet-wide atomic convergence. Each claim must be reported independently.

### V3.2.2 Retain the existing D0–D3 model

The source already declares `TrustTier::{D0TypedData,D1ConstrainedPlan,D2SandboxedComponent,D3NativeCompiled}` and `DynamicResourceKind` in `crates/kernel/src/lifecycle/resource_envelope.rs`. V3 retains these trust/change classes.

| Tier | Source-backed meaning | Examples | Host rebuild | Required admission proof |
|---|---|---|---|---|
| D0 — Typed data | Typed, schema-governed runtime values | Config, feature flags, route manifests, tenant overlays | No, for supported runtime-managed data | Schema validation, signature/integrity where remotely distributed, scope/version checks, compiled snapshot and rollback |
| D1 — Constrained plan | Declarative rules compiled into a bounded plan | Policies, decision tables, validation constraints, workflow definitions | No, where the approved interpreter/compiler and schema remain unchanged | Typed grammar, static validation, complexity limits, policy simulation, deterministic compilation, negative/security tests |
| D2 — Sandboxed component | Independently packaged executable code under a constrained host ABI | WASM plugin/component | Host: no; guest artifact: yes, produced separately | Signed digest, ABI/WIT compatibility, manifest/dependency verification, trust/revocation, least-privilege imports, budgets, isolation, readiness and generation cutover |
| D3 — Native compiled | Host/framework/native source and build inputs | Rust host, runtime, kernel, native provider/adapter implementation, build scripts | Yes, unless a separately specified and qualified process boundary is used | Reproducible build, toolchain and dependency provenance, tests, SBOM, signing, migration compatibility, staged deployment and rollback |

Documentation changes are not executable runtime resources. They may not need a host build, but they still must be reviewed and generated documentation checks must run. An unknown or ambiguous executable change is D3 until a reviewed schema/manifest proves otherwise.

### V3.2.3 The classifier is a planner, not a trust authority

The repository has two related but distinct mechanisms:

1. `automation/keel-analyzer/src/devloop.rs`: semantic path classification, content snapshots, changed-unit digests and build scheduling. Its module comment describes the three stages and says unchanged digests skip Cargo.
2. `crates/build/src/planner.rs`: classifies semantic change classes and maps supported dynamic resources to D0/D1/D2, with native/unknown treated as D3.

These mechanisms are valuable but a path suffix or directory name must never grant production trust. They may optimize the developer loop; they cannot issue grants, approve module provenance or prove that an artifact is safe. Production tier admission must derive from the exact signed manifest, schema, artifact format, policy and evidence bound to the content digest. If path classification says D0 but the artifact contains native executable semantics, validation must reject it as a classification mismatch.

Required hardening:

- Replace ambiguous path-only production decisions with manifest-first typed inventory and package ownership data.
- Treat symlinks, junctions, path traversal, case-folding collisions, renamed files, deleted files, generated files and untracked files explicitly.
- Hash actual contents and relevant dependency closure; mtime-only detection is insufficient.
- Include schema/compiler/ABI versions in digest cache keys.
- A missing cache record is a cache miss, never evidence that a build is unnecessary.
- A failed or interrupted previous build cannot publish a successful digest cache entry.
- Unknown, conflicting or unclassified changes must select the conservative D3/rebuild path.
- Run the same classifier contract in CLI, `xtask`, CI and release qualification; generate shared fixtures rather than duplicate hand-maintained lists.

### V3.2.4 No-rebuild development loop

The target `kelson dev` flow is:

1. **Observe:** watch the canonical application root, module manifests, source, config, route/policy/workflow declarations, migrations, toolchain and lock inputs.
2. **Classify:** determine the semantic change and owning application/module/package using validated manifest plus dependency graph.
3. **Fingerprint:** content-hash changed files, all relevant transitive inputs and schema/ABI/toolchain identifiers.
4. **Plan:** derive the smallest valid unit closure; show why each unit is rebuilt, revalidated, reloaded or ignored.
5. **Execute:** run only the required native module build or dynamic validation/compile path.
6. **Prepare:** validate a candidate without mutating the active runtime.
7. **Preview:** show affected routes/operations, permissions, tenant scopes, migrations, consumers and expected runtime revision changes.
8. **Activate:** publish an immutable generation through the same safe runtime contract used by production, using dev-only trust policy where appropriate.
9. **Verify:** run focused smoke/contract tests and retain a rollback snapshot.
10. **Explain:** return structured diagnostics, changed files, selected class, work executed and exact reason a host build was or was not performed.

The current CLI's `cmd_dev_classes()` returns a list of hot-reloadable classes (`config`, `templates`, `wasm_modules`) and rebuild/restart classes (`native_rust_crates`, `kernel_host`). That is a classification response, not yet an end-to-end watcher, scheduler, activation or verification pipeline. V3 requires the command to execute and evidence the workflow.

### V3.2.5 Production module/artifact update pipeline

```text
Author source / declarative change
        |
        v
Build or validate the change at the correct tier
        |
        v
Canonical manifest + dependency closure + ABI/schema contract
        |
        v
Content digest + SBOM + provenance + signature
        |
        v
Immutable artifact store / signed target metadata
        |
        v
Control-plane candidate admission and compatibility decision
        |
        v
Per-node prepare: fetch -> digest -> signature/trust/revocation -> ABI
        |       -> capability policy -> resource capacity -> schema readiness
        v
Stage candidate generation (not yet serving)
        |
        v
Readiness checks + canary observations + explicit approval policy
        |
        v
Durable activation commit with monotonic generation + fencing epoch
        |
        v
Atomic serving snapshot publication; new work pins new generation
        |
        v
Old generation refuses new work, drains existing leases, then retires
        |
        v
Observed-state reconciliation, audit record and rollback window
```

A node that cannot verify the candidate must retain the last known-good generation or enter quarantine according to the deployment policy. It must never serve an unverified candidate merely to make fleet progress appear healthy.

### V3.2.6 Signed module manifest contract

Every dynamically executable module must carry a strict manifest with at least:

- schema identifier and manifest version;
- stable module ID, publisher identity, semantic version and release channel;
- artifact type (core WASM module or Component Model component), target architecture/ABI and exact artifact digest/size;
- entrypoint and exported operation IDs with input/output schemas;
- required host API/WIT world and compatible version range;
- dependency IDs, version constraints, dependency closure and cycle rules;
- requested capabilities, data classification, tenant/environment/application scope;
- declared memory, CPU/fuel, wall-time, concurrency, result-size and host-call budgets;
- required configuration and secret references (never secret values);
- migration/schema compatibility declaration and expand/contract requirements;
- provenance, SBOM, signature envelope, signer role, trust-root/key ID and revocation data;
- replay/rollback policy, activation health checks and operational owner.

Unknown critical manifest fields must be rejected. Optional fields require explicit extension semantics. Duplicate IDs, ambiguous versions, undeclared imports, missing dependencies, cyclic dependencies or inconsistent digest/size declarations must reject the candidate before activation.

### V3.2.7 Artifact distribution and anti-rollback

Use content-addressed immutable artifact storage and a signed update metadata design. TUF's root/targets/snapshot/timestamp roles provide a relevant model: threshold trust, delegated targets, consistent metadata snapshots, hashes/lengths and short-lived timestamp metadata help resist key compromise, mix-and-match, rollback and freeze attacks. KELSON's existing release code already records TUF-related validation; the implementation must be reconciled to one canonical verifier and one durable anti-rollback state.

The release artifact should bind:

- source revision and exact build inputs;
- artifact digest and size;
- SLSA/in-toto provenance and SBOM;
- compiler/runtime/tool versions and build environment identity;
- module manifest digest and ABI/WIT version;
- migration compatibility range;
- intended tenant/application/environment/node scope;
- signer identity/key role and trust-chain reference.

Never use a mutable URL as artifact identity. Downloads are untrusted until digest, metadata, signature, trust policy, expiry, revocation, scope and compatibility are verified.

### V3.2.8 Dynamic ABI: prefer a versioned portable contract

The current repository has a core-WASM guest ABI v1 and an optional Component Model ABI v2 behind a Cargo feature. The workspace pins `wasmtime = 36.0.19`; `platform/keel-wasm` exposes `component-model` as an optional feature. The target must not assume that a feature-gated Component Model ABI is enabled or production-qualified merely because component types exist in source.

Target policy:

- Keep the external module ABI language-neutral and explicitly versioned.
- Prefer WIT/Component Model contracts for independently versioned portable modules, with a KELSON-owned stable world and explicit resource/capability types.
- Keep core-module ABI v1 only as a compatibility profile with an explicit deprecation policy; do not silently mix it with component ABI v2.
- Pin an exact producer/consumer toolchain and runtime compatibility matrix; test old/new artifact combinations before changing the default.
- Do not expose Rust's native ABI as the cross-version plugin ABI. The Rust Reference states that the Rust ABI has no stability guarantees; a native integration must use a separately governed stable ABI (e.g. a narrow C ABI) and still manage ownership, allocator, panic, unwinding, version and memory-safety hazards.
- Avoid exposing raw host objects, trait objects, `Box`, `Vec`, Rust strings, references or compiler-private types across independently built plugin boundaries.
- Treat WASI/component-model preview features as versioned profile choices. The Component Model documentation records WASI 0.3 as adding native async functions, streams and futures, but producer/consumer toolchain support must be tested and pinned rather than assumed universally available.

### V3.2.9 Sandbox/resource contract

The current WASM host already has fuel accounting, a default linear-memory cap, epoch-based deadlines, per-module concurrency budgets, a prepare/commit/drain lifecycle, capability-aware host imports and tests for resource handling. Preserve these as foundations.

Harden them into a complete guest budget:

- Fuel/instruction budget and wall-clock deadline are separate controls; neither should be presented as a precise substitute for the other.
- Bound guest linear memory, table growth, instance count, stack/recursion, input/output bytes and host-call count.
- Bound per-module, per-tenant and process-wide concurrency; enforce fair admission and prevent one tenant/module from exhausting a shared pool.
- Bound CPU/memory outside the WebAssembly linear memory using process/container/OS controls where the deployment platform supports them. Wasmtime's `ResourceLimiter` specifically documents that it does not account for all memory used by a Store or embedder allocations.
- Restrict host imports to a generated allowlist; a guest never gets direct ambient filesystem, network, secret, database or key access.
- Convert host access into typed calls through an authorization/capability broker that verifies the live execution context, tenant, resource, action, grant revision, deadline and runtime generation.
- Bound queue wait, guest execution, host I/O and result encoding separately.
- Apply cancellation/deadline to host calls, not only guest instruction execution.
- Do not rely on sandbox memory reset to replace tenant isolation or authorization.
- On traps, timeouts, memory exhaustion, host-call errors and panic-like guest conditions, return typed failures, emit sanitized evidence and release all resources.

Wasmtime's documentation explains fuel and epoch interruption, and notes that very large bulk-memory instructions can affect interruption granularity; strict deadline designs should therefore combine instruction/time controls with bounded memory. ResourceLimiter limits instance memories/tables but not all Store or embedder memory. These limits must be layered with OS/container quotas and host budgets.

### V3.2.10 Module instance strategy and performance

The current `WasmPlugin::call` path documents fresh instantiation per invocation. That provides a simple state-isolation baseline but may make instantiation overhead dominant for high-throughput modules. Do not optimize by sharing mutable guest state indiscriminately.

Benchmark three approaches under identical workloads:

1. Fresh instance per call — simplest isolation, higher instantiation cost.
2. Bounded per-module instance pool — lower instantiation overhead, requires reset/poison handling and strict no-cross-request state leakage tests.
3. Tenant- or security-domain-scoped instance pool — stronger state boundary with more memory pressure and pool complexity.

Cache compiled module/component code by a key that includes artifact digest, Wasmtime/runtime version, target, ABI/WIT world, feature set and compilation configuration. Never cache only by module name or semantic version. Cache eviction must respect active-generation leases. Rejected or revoked artifacts must not remain callable through stale handlers.

### V3.2.11 Immutable runtime generation as the only cutover unit

The current `RuntimeSnapshot` model already records a monotonically increasing generation and separate route, config, flag, policy and module pin revisions. Keep those revision dimensions visible; do not collapse them into one number.

A generation is a complete coherent tuple:

```text
Generation N = {
  application_plan_digest,
  routes_revision,
  config_revision,
  feature_revision,
  authorization_policy_revision,
  module_id -> artifact_digest + ABI + manifest_revision,
  provider_set_revision,
  schema_compatibility_window,
  runtime_compatibility_profile,
  activation_fence,
  trust/evidence references
}
```

The request/job execution context must pin exactly one generation and its revisions for its lifetime. A handler must not resolve a new route under generation N+1 and a module under N, or use a new policy with an old operation plan unless the compatibility contract explicitly permits that combination.

Generation ID is monotonic and never reused. Rollback to older code/data publishes a **new, higher generation** pointing at previously verified artifacts; it does not decrement the generation counter or resurrect a stale activation token.

### V3.2.12 Activation state machine

Use explicit durable states, not ad hoc booleans:

```text
Discovered
  -> Parsed
  -> Verified
  -> Compatible
  -> Prepared
  -> Ready
  -> Candidate
  -> Canary
  -> Committed
  -> Active
  -> Draining
  -> Retired

Any pre-commit state may transition to Rejected/Expired/Aborted.
Post-commit failures transition to Degraded/Quarantined/RollbackRequested, not back to Prepared.
```

Required invariants:

- Candidate preparation is side-effect bounded and does not alter active pointers.
- Candidate failure leaves active generation byte-for-byte identical.
- Activation commit is idempotent and fenced by durable authority.
- Duplicate delivery of activation commands cannot create duplicate side effects.
- Uncertain commit is reconciled by reading the authoritative receipt, not by guessing.
- A stale leader or serving process cannot write after its fencing epoch is superseded.
- New work pins the new generation only after commit; existing accepted work remains pinned or is safely cancelled/fenced.
- Drain blocks new admissions before waiting for in-flight leases.
- Drain timeout is observable and policy-governed; it cannot silently mark an old generation fully retired.
- Rollback target must still pass current trust, revocation and compatibility checks.
- Every transition records actor, reason, source/target generation, artifact digest, policy version, fence, time, per-node result and evidence references.

### V3.2.13 Schema and data evolution across generations

No-rebuild module activation must not bypass database change governance.

Use expand/migrate/verify/contract:

1. Expand schema with additive nullable columns/tables/indexes and backward-compatible constraints.
2. Deploy code that can read old and new representation while writing a single canonical form.
3. Backfill in bounded, resumable batches with idempotency and progress checkpoints.
4. Verify counts, constraints, checksums, tenant isolation, query plans and data invariants.
5. Promote the generation that depends on new fields only when all serving/worker versions support them.
6. Contract old schema only after all old generations are drained and rollback windows close.

The compatibility gate must examine API, operation schemas, events, workflow checkpoints, job payloads, DB schema, indexes, data encodings, module ABI and runtime versions. A module cannot declare “compatible” without a tested compatibility fixture.

### V3.2.14 Fleet rollout and recovery

Control plane is the durable authority for desired generation and fencing. Serving nodes report observed state; they do not self-elect a new desired version. The fleet controller reconciles desired versus observed state.

The rollout engine must support:

- ring/canary strategy by environment, region, node pool, tenant cohort or percentage;
- minimum healthy capacity and per-zone availability limits;
- explicit pause/abort thresholds for error rate, p95/p99 latency, saturation, failed health checks, DB errors, policy denials and module traps;
- offline nodes and delayed acknowledgements;
- stale nodes, revoked nodes, key rotation and expired trust evidence;
- mixed-version serving windows with strict compatibility declarations;
- rollback with monotonic generation and current fences;
- crash recovery at every transition and uncertain durable commit;
- full desired/observed reconciliation after control-plane or serving-node restart.

Do not promise a global instantaneous atomic swap across independent nodes. Define the rollout consistency model and the maximum tolerated mixed-generation window. For operations requiring a global barrier, use an explicit coordinated barrier and demonstrate how it behaves under node loss/partition; otherwise fail closed or remain in canary.

---

## V3.3. Developer experience as a first-class product

### V3.3.1 One simple front door, progressive disclosure underneath

A developer should learn a small stable surface:

```text
kelson new <app> --profile <starter|saas|business|enterprise>
kelson dev
kelson check
kelson test
kelson release verify <artifact>
kelson deploy <environment>
kelson explain <diagnostic-or-capability>
```

The command set above is the target command UX, not a claim that all commands are implemented. Existing command implementations and supported CLI behavior must be audited before freezing syntax.

A developer-facing facade should provide:

- a single curated `prelude` for common app code;
- stable route/operation/module/port registration;
- typed request/response/error contracts;
- typed configuration and secret references;
- generated migrations and test scaffolds that require review;
- compile-time and `kelson check` diagnostics before runtime boot;
- explicit escape hatches for advanced operations with guardrails;
- no requirement to import `crates/control`, database adapter internals or release-signing internals.

“Easy to use” does not mean magical global state. The API should be concise while preserving visible transaction, authorization, idempotency, tenant, deadline and side-effect contracts.

### V3.3.2 CLI command contract

Every CLI command has:

- stable command ID and documented syntax;
- safe default behavior and explicit dry-run where meaningful;
- stable exit codes (success, user/config error, policy denial, transient dependency, failed verification, internal error);
- human output and machine-readable JSON output;
- structured diagnostic code, file/line, cause, evidence and safe remediation;
- redaction of passwords, tokens, private keys, tenant secrets and PII;
- bounded execution and cancellation behavior;
- idempotency for mutating commands where retries are possible;
- audit record for production operations;
- compatibility/version declaration for automation clients.

Destructive commands must show the exact scope (application, environment, tenant, generation, artifact) and the irreversible consequences. CI may use a policy-approved non-interactive mode.

### V3.3.3 Required DX commands

| Command | Required behavior |
|---|---|
| `new` | Generate a canonical three-layer app, choose minimal profile, write lockfile and explain generated files |
| `dev` | Watch, classify, fingerprint, schedule, validate and hot-activate eligible D0–D2 changes; rebuild D3 only; explain each decision |
| `check` | Validate app config, module graph, dependency direction, operation schemas, permissions, migrations, ABI and resource budgets without mutating production state |
| `test` | Run deterministic unit/contract/integration profiles; report omitted tests and why |
| `test:db` | Run real PG and MySQL qualification using isolated databases and explicit cleanup |
| `test:security` | Run negative/adversarial policy, identity, tenant, replay, artifact and extension tests |
| `test:recovery` | Run process-kill, uncertain-commit, stale-fence, duplicate-delivery and rollback scenarios |
| `bench` | Run reproducible baseline and compare p50/p95/p99, throughput, allocation, memory and saturation |
| `module:inspect` | Explain module manifest, digest, ABI, dependency closure, grants, compatibility and trust status |
| `module:verify` | Verify bytes, size, digest, signature, trust root, role, expiry, revocation, provenance, SBOM and ABI |
| `module:stage` | Stage candidate only; must not change live generation |
| `module:activate` | Request durable authority commit, canary and generation publication |
| `module:drain` | Stop new work on a generation, report in-flight leases and timeout details |
| `module:rollback` | Activate a trusted compatible prior artifact under a new monotonic generation |
| `generation:explain` | Display all generation revisions and why the node is or is not admitted |
| `db:plan` | Show SQL, lock type, expected duration, compatibility, rollback limits and affected tenant scope |
| `db:migrate` | Apply authorized migration under lease/fencing and emit migration receipt |
| `doctor` | Check local toolchain/provider/trust/runtime/DB readiness without exposing secrets |
| `release:verify` | Validate artifact, provenance, SBOM, manifest, policy and compatible target before deploy |
| `deploy` | Perform policy-bound staged rollout and expose desired/observed per-node state |
| `ops` | Inspect service/tenant/module/generation health, queue lag, active leases, SLOs and runbook paths |

### V3.3.4 Error and diagnostic design

Diagnostics should be structured as:

```json
{
  "code": "KEEL-MODULE-ABI-INCOMPATIBLE",
  "severity": "error",
  "summary": "The candidate module requires an unsupported host ABI.",
  "subject": { "module": "orders.tax", "candidate_digest": "sha256:..." },
  "expected": { "host_abi": "keel:module/2" },
  "actual": { "module_abi": "keel:module/3" },
  "action": "candidate_rejected",
  "remediation": ["Build against the supported module ABI or upgrade the host through a qualified release."],
  "evidence_ref": "..."
}
```

Do not return raw internal stack traces, key material, database URLs or unfiltered guest output to public clients. The public HTTP mapping should follow a consistent machine-readable problem-details contract (RFC 9457), while private logs retain sanitized diagnostic context.

### V3.3.5 Documentation as executable product surface

Generate API, module, route, config, CLI, capability and version references from canonical schemas/registries where feasible. Every tutorial must be built and tested in CI. Each example must declare whether it is educational, local-only, production-capable or a qualification fixture. A docs change that breaks a golden-path test must fail CI.

---

## V3.4. Enterprise reliability and security contracts

### V3.4.1 Request and operation envelope

Every admitted operation must have a typed, bounded execution envelope with:

- verified principal/issuer and actor/delegation context;
- tenant, legal entity, branch/resource scope where applicable;
- operation ID and version;
- runtime generation and route/config/policy/module revision pins;
- correlation, trace and idempotency IDs;
- monotonic deadline and cancellation token;
- declared capabilities and authorization decision/evidence revision;
- data classification and audit requirements;
- resource class, concurrency and queue limits;
- transaction/unit-of-work context where applicable.

Caller-supplied tenant or principal fields are untrusted claims. A verified context is created by the trusted ingress/issuer and revalidated at sensitive operation boundaries. Framework APIs must make it difficult to construct a “verified” identity from arbitrary application data.

### V3.4.2 Authentication and authorization

- Keep authentication, authorization, tenant membership, resource ownership and elevation as distinct decisions.
- Use explicit authentication adapters and federation protocols; OAuth deployments must follow RFC 9700 security best current practice and applicable OpenID Connect profiles.
- Authorization is default deny and checks subject, action, resource, tenant, owner/relationship, policy revision, risk, delegation and current grant/revocation state.
- A route's public flag is not a grant; an operation capability declaration is not a grant; a tenant ID is not proof of membership.
- Caches must include policy/grant/tenant/identity revisions and fail closed when revocation freshness cannot be established for a sensitive action.
- Emergency elevation is time-bounded, scoped, approved, reasoned and audited; it must not become a standing bypass.
- Ensure worker and workflow identities are separate from human identities and use least-privilege service principals.

### V3.4.3 Tenant isolation is end-to-end

Tenant isolation covers SQL tables, DB roles, cache keys, blob/object prefixes, search indexes, job queues, workflow checkpoints, events, idempotency records, telemetry, exports, backups and module state.

PostgreSQL RLS is a useful independent enforcement boundary, but the PostgreSQL documentation notes that table owners normally bypass RLS unless forced, superusers and `BYPASSRLS` roles bypass it, and referential-integrity checks can expose covert channels. Tests must include the exact production DB roles and `FORCE ROW LEVEL SECURITY` decisions; tests run as superuser are insufficient.

MySQL must be separately qualified because it does not offer the same PostgreSQL RLS mechanism. Schema/database separation, tenant-bound pool routing, non-forgeable handles, query scopes and independent DB credentials must be designed and tested as a distinct security model. Do not claim database parity from a shared Rust trait alone.

### V3.4.4 Durable execution semantics

- At-least-once delivery is the default assumption for jobs/events unless a stronger end-to-end guarantee is proven.
- Use transactional outbox/inbox and durable deduplication to prevent duplicate business effects.
- Idempotency keys need operation/tenant scope, bounded validity and payload digest checks; the same key with different intent must conflict.
- Ordered work uses aggregate sequence/cursor and fencing; queue order alone is not a business consistency guarantee.
- Leases have DB/authority time source, monotonic fencing token, renew/expiry behavior and stale-worker rejection.
- Workflow checkpoints bind workflow definition version and runtime compatibility; compensation is durable and observable.
- External effects use provider idempotency where available plus an explicit uncertain-outcome reconciliation path.
- Retries have bounded attempts, jitter, retry budget, DLQ/quarantine semantics and operator recovery runbooks.

### V3.4.5 Resilience and graceful shutdown

The host owns all long-lived tasks and resources. It must stop admission, signal cancellation, wait under bounded deadlines, drain accepted jobs/requests, close providers in reverse dependency order and record incomplete shutdown work. Task cancellation is not proof that blocking work stopped; blocking operations require their own bounded process/resource strategy. Tokio's task documentation notes that runtime shutdown cancels async tasks, while started `spawn_blocking` tasks cannot be forcibly aborted. The shutdown contract must account for that difference.

For each external dependency define:

- connect and request timeout;
- pool maximum and acquisition timeout;
- concurrency/semaphore budget;
- retry classification and total deadline;
- circuit-breaker/degraded-mode policy, if safe;
- health/readiness semantics;
- failure telemetry and runbook.

Optional providers may degrade only when the capability is truly optional and the degraded contract is explicit. Security, durability, tenant context, required audit and payment/ledger correctness are not optional dependencies.

---

## V3.5. Performance architecture — faster by measurement, not adjectives

### V3.5.1 Product requirement

KELSON should make common application paths fast by default while preserving isolation and correctness. No “1000x faster” statement is acceptable without naming the baseline, hardware, workload, correctness conditions and measurement method.

### V3.5.2 Hot-path budget

The serving path should be:

1. Parse transport and enforce ingress limits.
2. Obtain/verify context once at the trust boundary.
3. Pin one immutable runtime snapshot.
4. Resolve a precompiled route/operation binding.
5. Evaluate cached policy with revision/freshness checks.
6. Execute a typed handler using bounded resources.
7. Commit the transaction/outbox atomically.
8. Emit low-overhead telemetry asynchronously or through bounded exporters.

Do not repeatedly parse manifests, resolve dependency graphs, perform filesystem lookups, fetch remote config or enumerate dynamic plugin registries per request.

### V3.5.3 Performance techniques and constraints

- Compile manifests, route tables, validation plans and policy plans during candidate preparation, not on each request.
- Keep runtime generations immutable and publish a new snapshot atomically; benchmark read-side synchronization before choosing a lock-free primitive.
- Prefer static dispatch and generics for trusted, hot internal calls; use trait objects at stable extension seams; use WASM for separately versioned/untrusted executable modules.
- Avoid a global service locator and a shared mutable global registry on the request path.
- Keep allocation and cloning measured; use borrowed data / `Bytes` / typed slices where safe, but do not create lifetime complexity without a demonstrated win.
- Use bounded channels and queues; unbounded buffering turns load spikes into memory exhaustion.
- Isolate blocking DB/file/CPU work from Tokio async worker threads; bound `spawn_blocking` or dedicated pools.
- Use pre-sized and bounded serialization buffers and reject oversized request, response and event payloads.
- Cache compiled guest code by full compatibility key; consider bounded guest-instance pools only after isolation tests and benchmark proof.
- Measure route table lookup, policy evaluation, serialization, DB checkout, SQL, event publish, WASM compile/instantiate/call and telemetry separately.
- Avoid unbounded metric labels such as tenant ID, user ID, request path with arbitrary values or artifact digest; retain high-cardinality detail in logs/traces/audit with access controls.

### V3.5.4 Required benchmark profiles

| Profile | Workload | Metrics |
|---|---|---|
| Minimal host | Empty route and health endpoint | startup, RSS, p50/p95/p99, idle CPU |
| Typical CRUD | Read/write with PG and MySQL adapters | throughput, DB checkout, SQL latency, allocations, error rate |
| Multi-tenant | Hundreds/thousands of tenants with skew | isolation, noisy-neighbor fairness, cache efficiency, p99 by workload class |
| Authorization-heavy | RBAC/ABAC/relationship checks | policy p50/p95/p99, cache hit and revocation propagation |
| Event/job | Outbox/inbox, lease claim, dedupe, retry | backlog, end-to-end lag, duplicate side effects, recovery time |
| WASM | cold/warm compile, instantiate, pool and call | startup, compile, instantiate, CPU, memory, trap rate, p99 |
| No-rebuild activation | D0/D1/D2 cutover under live traffic | prepare/commit duration, success rate, old-generation drain, errors and no-host-build evidence |
| Saturation | overload and dependency failure | queue growth, rejection, fairness, memory, recovery to steady state |
| Fleet rollout | mixed versions, node loss, partitions | convergence time, mixed-generation window, rollback, stale-fence rejection |

Record CPU model, memory, OS/kernel, storage, DB version/config, Rust toolchain, Wasmtime version/features, compiler flags, container limits, data size, concurrency, warm/cold cache and source digest with every benchmark.

### V3.5.5 Acceptance thresholds

First establish a reproducible minimal host and application baseline. Then set per-profile budgets. Initial engineering guardrails may include:

- No unexplained >5% throughput regression or >10% p95 latency regression in a stable repeated benchmark lane.
- Every middleware/policy/extension seam has an incremental overhead measurement against the same direct baseline.
- No linear per-request growth in memory or retained generations under steady load.
- No queue or pool may grow without a hard configured ceiling and backpressure behavior.
- Candidate preparation and activation must not cause a measurable breach of the serving SLO; otherwise the rollout pauses or uses a separate warm-up lane.
- No benchmark can pass by skipping tenant/policy/audit behavior present in production.

These are starting guardrails to calibrate after collecting stable baselines, not claims that the current repository meets them.

---

## V3.6. API, contracts and compatibility governance

Version independently:

- public Rust facade APIs;
- CLI command schemas and exit semantics;
- application module manifest;
- operation input/output schema;
- route/API contract;
- event/job payload schema;
- workflow definition/checkpoint schema;
- policy grammar/engine semantics;
- WASM core ABI and WIT world/component ABI;
- runtime snapshot schema;
- DB migration/schema version;
- release manifest, provenance and attestation schema.

Each versioned contract needs an owner, support window, deprecation policy, compatibility checker and test fixtures. A framework semver release must not hide a breaking change in an external module ABI or persisted workflow checkpoint.

OpenAPI 3.2.1 is listed among published versions as of the reviewed date; OpenAPI should be generated from the canonical route/schema registry, with a pinned supported version and compatibility-diff checks. RFC 9457 should define the public HTTP problem-details envelope. Internal Rust errors should retain typed variants and causality, while HTTP mapping intentionally avoids exposing debugging internals.

### V3.6.1 Compatibility matrix

| Change | Old host / old module | New host / old module | Old host / new module | Rollback concern |
|---|---|---|---|---|
| Config schema additive | Must remain valid | Must remain valid | New config may be rejected on old host | Keep prior config snapshot |
| Policy DSL | Existing semantics pinned | Explicit compiler migration | Reject unsupported compiler version | Re-evaluate old policy trust/revocation |
| Route/operation | Preserve old route behavior through window | Migrate under compatibility registry | Reject unknown operation/schema | Avoid route to missing handler |
| WASM ABI v1 | Existing support only | Compatibility adapter if approved | Never assume new ABI can run on old host | Preserve old artifact and ABI host |
| Component/WIT v2+ | Feature/profile gated | Versioned world compatibility | Reject unknown imports/types | Preserve old component/host pair |
| DB schema | Expand-first compatibility | Old code/new schema must be tested | New code/old schema must be tested | Destructive contract migration blocks rollback |
| Workflow/job payload | Old checkpoint and payload remain readable | Reader compatibility required | Version-pinned migration or reject | Never reinterpret persisted checkpoint silently |

---

## V3.7. Observability and operational governance

### V3.7.1 Correlation model

Propagate standard trace context across HTTP, jobs, workflows, events, module host calls and control-plane commands. Use OpenTelemetry semantic conventions where they fit. Keep trace correlation separate from authorization identity: trace headers arriving from an untrusted caller are not proof of identity. Do not place credentials, PII, tenant secrets or sensitive business data in baggage. Use bounded attributes and redact before exporters.

Core dimensions:

- service/application/environment/region/node;
- source revision/release digest/runtime generation;
- route/operation/module ID and version;
- tenant-safe internal pseudonymous ID only where approved and cardinality-bounded;
- policy/config/route/feature revision;
- trace ID, job/workflow/event and idempotency identifiers in logs/audit, not unbounded metric labels;
- provider/dependency, error class, retry count and queue/lease state.

### V3.7.2 SLOs

Define SLIs and SLOs for:

- request availability and latency by operation class;
- error budget burn and dependency error rates;
- queue lag, job completion and retry volume;
- workflow completion and compensation backlog;
- module activation success, prepare duration and drain completion;
- fleet desired/observed generation convergence;
- tenant isolation denials and authorization freshness;
- backup success, restore success and RPO/RTO;
- key rotation/revocation propagation;
- data migration completion and verification.

Every SLO has an owner, measurement query, window, target, exclusions, burn alerts and runbook. Do not define SLOs from averages alone; include tail latency and saturation indicators.

### V3.7.3 Operations and supportability

Every production capability needs:

- health/readiness/live semantics, with readiness tied to actual dependencies and the current generation;
- operational diagnostics that do not expose secrets;
- retry/quarantine/replay/runbook procedures;
- backup and restore ownership, schedule, retention and verification;
- incident severity, escalation and evidence preservation;
- capacity model and saturation alert;
- upgrade, downgrade and rollback procedure;
- tenant-specific support access with just-in-time approvals and audit.

---

## V3.8. Enterprise reference applications and adoption strategy

KELSON is only proven as a general framework if independent teams can build applications without copying KELSON internals or bypassing its security/reliability contracts.

Qualify these reference apps through the same three-layer structure:

1. **Multi-tenant SaaS:** organization onboarding, invitations, RBAC/ABAC, tenant isolation, subscription entitlements, feature flags, audit and exports.
2. **Healthcare/clinic operations:** facility hierarchy, patient records, appointment workflows, consent, sensitive access, strict audit and partitioning.
3. **ERP/approval workflow:** aggregates, multi-step approvals, human tasks, SLA timers, durable state machines, retries and compensation.
4. **Commerce/order:** inventory reservation, payment provider, idempotency, webhooks, refunds, outbox/inbox and reconciliation.
5. **B2B identity/API platform:** OIDC/OAuth integration, client credentials, key rotation, tenant memberships, quotas and audit.
6. **High-write event platform:** ordered aggregate events, replay, dedupe, consumer rebalancing, backpressure and disaster recovery.
7. **Agent-enabled enterprise application:** tool/MCP contracts, verified identity, scoped credentials, human approval, output validation and complete audit.

Each reference application must include one successful end-to-end journey, negative authorization tests, concurrency/race tests, real databases, restart/recovery tests, migration compatibility, operational dashboards and runbooks. At least one reference application should be built by a team that did not implement the framework; otherwise KELSON is testing its own assumptions.

---

## V3.9. Threat model and adversarial failure matrix

| Failure/attack | Required prevention/detection | Required evidence |
|---|---|---|
| Forged verified principal | Unforgeable issuer-only construction; signed context; live verification | Constructor/API tests, forged envelope tests, replay tests |
| Tenant ID substitution | Membership/scope proof + DB isolation + resource ownership | Cross-tenant read/write/export/job/cache/search tests |
| Stale policy/cache after revocation | Revisioned policy cache and bounded revocation propagation | Concurrent revoke/use tests and stale-cache denial |
| Tampered module bytes | Content digest and signature before decode/compile | One-byte mutation rejection and exact digest receipt |
| Compromised publisher key | Role separation, threshold trust, revocation and key rotation | Compromised-key simulation, rotation overlap and revocation test |
| Rollback/freeze attack | Monotonic metadata versions, expiry, durable anti-rollback | Old metadata, expired timestamp, stale root, mirror replay tests |
| ABI confusion | Artifact format/header + ABI verification; no fallback path | Core-v1/component-v2 cross-mix negative tests |
| Overprivileged guest | Host import allowlist and per-call grants | Undeclared import, unauthorized host call, tenant-scope denial |
| Guest resource exhaustion | Fuel, memory, deadline, concurrency, host I/O and OS limits | Infinite loop, memory grow, large copy, slow host call, flood tests |
| Stale generation serves writes | Generation binding, durable fence and effect-time check | Old host/worker write after promotion rejected |
| Partial generation activation | Candidate prepare then durable commit and atomic snapshot publish | Crash at every transition; old generation remains whole |
| Uncertain DB commit | Durable receipt and reconciliation protocol | Kill connection around commit; exactly one business effect |
| Duplicate job/event | Inbox dedupe, idempotency and aggregate sequence | Duplicate/out-of-order/replayed delivery tests |
| Lease split-brain | Monotonic fencing epoch, lease expiry, independent verification | Two processes, partition, delayed heartbeat, stale token |
| Secret leakage through telemetry | Redaction, allowlisted attributes and exporter controls | Canary secret scan across logs/traces/metrics/crash reports |
| Cross-tenant guest memory leak | Per-call/tenant memory reset or isolated pool | Guest writes marker, different tenant cannot observe it |
| Compromised build runner | Isolated builders, provenance, signer separation and promotion policy | Untrusted runner rejected, attestation policy tests |
| Supply-chain dependency takeover | Lockfile, provenance, policy, SBOM and vulnerability review | Dependency mutation/replay and unapproved source rejection |
| Runtime update during transaction | Pin operation generation, transaction contract and compatibility | Long transaction across generation cutover remains coherent |
| Old workflow resumes on new code | Version-pinned checkpoints and migration | Restart old checkpoint against new generation, explicit migrate/reject |
| Rollback after irreversible schema contraction | Expand/contract gate and rollback eligibility | Contract migration blocked while old generation still eligible |

---

## V3.10. Evidence and production qualification system

### V3.10.1 Evidence is scoped to the exact claim

Every evidence result must include:

- unique run ID and gate ID;
- source revision/archive digest;
- exact command and arguments;
- host OS/kernel/architecture and privilege context;
- toolchain/compiler/runtime/dependency versions;
- workload/scenario identity and test fixture digest;
- start/end time and exit status;
- raw measurements/log/trace references;
- signed report or tamper-evident receipt;
- limitations and unrun subtests.

`PASS`, `NOT_RUN`, `BLOCKED`, `UNVERIFIED`, `FAILED` and `WAIVED_WITH_EXPIRY` must remain distinct. A missing measurement is not zero. A source guard is not a runtime test. A unit test is not a distributed crash test. An emulator is not physical hardware attestation. A manifest is not proof of actual loaded bytes.

### V3.10.2 No-rebuild proof protocol

For each D0, D1 and D2 scenario, use a controlled live serving process and record:

1. Host executable/image digest before the change.
2. Host process identity/start time before and after.
3. Runtime artifact/module digest before and after.
4. Change classification and dependency closure.
5. `RUSTC_WRAPPER` compiler launch ledger for Cargo-dispatched Rust compilation.
6. OS-level process tracing for compiler/linker/tool invocations not initiated directly by Cargo.
7. Build-system/tool invocation trace for custom compilers where OS filtering is insufficient.
8. Active runtime generation and module/route/config/policy revision before and after.
9. Request success/error/latency during activation.
10. In-flight old-generation request completion and new-generation request admission.
11. Rollback and crash-recovery result.
12. Final evidence report bound to the scenario and source digest.

A pass requires both compilation/process observers to report zero disallowed host compiler/linker starts, unchanged host executable/image digest, changed runtime revision as expected, and successful activation/rollback/recovery. Observer disagreement, missing ETW/eBPF session, missing digest, workload failure, stale evidence or incomplete trace is `UNVERIFIED`/`NOT_RUN`, never `PASS`.

Run cold-cache and warm-cache lanes. Include build scripts and custom subprocess compilers. The existing `xtask/src/zero_build_trace.rs` implements the concept of a `RUSTC_WRAPPER` layer plus a Windows kernel process-trace layer; this must be qualified on supported Windows runners and an equivalent Linux observer path (eBPF/audit/exec tracing) if Linux no-rebuild claims are supported. Platform support must be explicit; do not silently fall back to one observer.

### V3.10.3 Qualification matrix

| Scenario | Expected tier | Must prove |
|---|---|---|
| Change typed config value | D0 | Host digest unchanged; config revision increments; new generation published; no host compiler/linker process |
| Add/modify feature flag | D0 | Flag schema/target/tenant scope and rollout; unknown flag behavior; rollback |
| Change route declaration | D0 | Route plan regenerated and validated; routes do not bind missing handlers; generation coherence |
| Change tenant overlay | D0 | Correct tenant scope, no neighbor impact, cache invalidation and audit |
| Change policy/decision table | D1 | Parse/validate/simulate/compile; fail-closed policy; revision and revocation semantics |
| Change workflow definition | D1 | Existing checkpoints remain version-pinned; new instances use new definition; migration/rejection path |
| Publish new WASM module | D2 | Guest artifact built separately; host digest/process unchanged; signature/ABI/import/budget verification; activation/dispatch; rollback |
| Revoke a published WASM module | D2 | Future admissions fail immediately after policy propagation; in-flight calls drain or are terminated per policy; evidence persists |
| Modify native Rust handler | D3 | Correct build is triggered; release provenance and compatibility tests pass; safe rollout/restart |
| Change Cargo dependency/toolchain/build script | D3 | Native rebuild is mandatory; locked dependencies and provenance verified |
| Unclassified executable file | D3 | Conservative rebuild/stop; no guessed hot reload |
| Invalid signature or stale TUF metadata | Reject | Active generation unchanged; no unauthenticated fallback |
| Missing node acknowledgement | Degraded/paused | Fleet state shows partial rollout; no false success result |
| Crash after durable activation commit | Recovery | Reconciliation discovers authoritative commit and node converges safely |
| Crash before commit | Recovery | Candidate discarded or safely re-prepared; active generation unchanged |

### V3.10.4 Full qualification layers

- Static/schema/architecture and dependency-direction validation.
- Unit/property/model-based tests of lifecycle, graph, classifier, state machines and policy rules.
- Rust compile/test/Clippy/doc tests on the pinned toolchain.
- DB migrations/integration on supported PG and MySQL versions, using production-like roles.
- Multi-process and multi-node coordination, fencing, race and stale identity tests.
- WASM fuzzing, malformed bytecode, ABI confusion, host import and resource exhaustion tests.
- Security tests mapped to OWASP ASVS 5.0.0 and NIST SSDF practices.
- Build provenance, SBOM, signature, TUF update and revocation tests.
- Performance, soak, burst and saturation tests.
- Chaos/fault injection and disaster recovery.
- Installer, upgrade, rollback and supported OS/architecture matrix.
- Independent application-team golden-path and usability qualification.

---

## V3.11. Standards and technical references

The following are alignment references, not certifications or blanket compliance claims. Each KELSON requirement must map to the applicable control and be qualified in the target deployment.

| Area | Reference | How KELSON should use it |
|---|---|---|
| Application security verification | OWASP ASVS 5.0.0 | Requirement/control catalog for app and API security acceptance |
| Secure SDLC | NIST SP 800-218 SSDF v1.1 | Secure build, review, vulnerability response, provenance and supplier practices |
| Zero trust | NIST SP 800-207 | Resource-centric identity and authorization; no implicit network/location trust |
| OAuth security | RFC 9700 / BCP 240 | Secure OAuth client/server profiles and deprecation of weak flows |
| HTTP API error semantics | RFC 9457 | Machine-readable problem responses without exposing debug internals |
| API description | OpenAPI 3.2.1 or a pinned supported version | Canonical API contracts and generated client/compatibility tests |
| Software supply chain | SLSA 1.2, in-toto | Build provenance, artifact origin and attestation policy |
| Update integrity | The Update Framework (TUF) | Root/targets/snapshot/timestamp roles, delegation, expiry and rollback protection |
| Portable extension ABI | WebAssembly Component Model/WIT, WASI profiles | Language-neutral extension contracts with explicit version compatibility |
| WASM sandbox | Wasmtime documentation and API contract | Fuel, epoch interruption, memory/resource limits and capability-based host imports |
| Telemetry | OpenTelemetry semantic conventions and W3C Trace Context | Cross-signal correlation with bounded, privacy-aware attributes |
| Feature management | OpenFeature specification | Vendor-neutral flag evaluation/provider contract where the existing KELSON flag system needs interoperability |
| Tenant data enforcement | PostgreSQL RLS documentation plus independent MySQL model | Database-side enforcement and engine-specific limitations/qualification |

Do not claim ISO 27001, SOC 2, PCI DSS, HIPAA, GDPR or other certification/compliance just because the framework supports controls. Those are deployment- and organization-specific obligations requiring a complete control environment, evidence, policies, contracts and independent assessment.

### V3.11.1 Research notes that affect design choices

- Rust's native Rust ABI has no stability guarantees. Therefore it is not a suitable cross-version plugin boundary for independently released native Rust crates; use a versioned portable ABI or a separately governed FFI boundary.
- WASI 0.3 introduces native asynchronous component functions, streams and futures in the Component Model documentation, but toolchain/runtime implementation compatibility must be pinned and tested. Do not turn a newly published preview feature into an unqualified production requirement.
- Wasmtime fuel and epoch deadlines solve different resource-control problems. Memory limits are not complete process-memory limits. Guest budgets must include host work and OS-level resource boundaries.
- TUF separates trust roles and update metadata to reduce exposure of online signing keys and prevent stale/mixed metadata. KELSON should use the pattern as a full update protocol, not merely a signed JSON manifest.
- PostgreSQL RLS defaults to deny when enabled without a matching policy, but owners, superusers and `BYPASSRLS` roles have bypass semantics; policy and DB role setup must be tested precisely.
- OpenTelemetry context can correlate traces, logs and metrics across process boundaries; externally supplied context must not be confused with trusted identity, and sensitive baggage must not be propagated.

---

## V3.12. Implementation programme — sequence by prerequisite, not feature count

This programme extends the current RF/KF roadmap; it does not rename or overwrite historical milestone evidence.

### Track A — Architecture and DX contract

**A1. Ratify three-layer model and package ownership.** Map every public API, package and adapter; assign owners; close canonicality decisions.  
**A2. Freeze public `keel` surface.** Define stable application prelude, supported module registration and versioned deprecation policy.  
**A3. Canonical app generator.** Generate the three-layer folders, one dependency, runnable app, test fixture, typed config and baseline security.  
**A4. Developer diagnostics.** Structured diagnostics, explain command, doctor command and docs/test alignment.

### Track B — Security and identity prerequisites

**B1. Close forgeable `VerifiedPrincipal` construction.** This is a release-blocking trust-boundary issue already identified in the current P0 status.  
**B2. Close identity/membership/authorization live enforcement and revocation freshness.**  
**B3. Close tenant resource enforcement for DB, cache, storage, events, jobs, search, exports, analytics and telemetry.  
**B4. Complete key lifecycle, secure bootstrap and independent trust-root distribution.  
**B5. Ensure operation effects are fenced with identity/grant/generation checks.

### Track C — No-rebuild executable path

**C1. Canonical module package index and immutable artifact resolver.**  
**C2. Signed manifest and artifact verification with ABI/dependency/grant/revocation policy.  
**C3. Host loader integration into `Eghil::prepare()` and application composition.  
**C4. Generated route/operation handler binding from verified module artifact bytes; no static `include_bytes!` or compile-time module list in the production dynamic path.  
**C5. Candidate generation combines plan, handler closure, routes, policies, config, module pins and provider revisions coherently.  
**C6. Serving dispatch pins generation and resolves the exact verified handler bytes.  
**C7. Durable activation, canary, fencing, rollback and restart reconciliation.  
**C8. Run D0/D1/D2 no-rebuild proof on Windows and supported Linux runners.  
**C9. Complete independent producer/consumer ABI conformance and compatibility matrix.

### Track D — Data, jobs and operations

**D1. Qualify PostgreSQL and MySQL as distinct products with live tests.**  
**D2. Close durable outbox/inbox, idempotency, scheduler, job lease and workflow state-machine recovery.  
**D3. Complete backup/restore, migration, node lifecycle, failover and DR qualification.  
**D4. Establish SLO dashboards, alerts, runbooks, operational CLI and incident evidence retention.

### Track E — Performance and adoption

**E1. Capture minimal Axum and direct-handler reference baselines.**  
**E2. Profile config/route/policy lookup, DB pools, runtime snapshot reads and WASM instantiate/call costs.  
**E3. Optimize only demonstrated bottlenecks; preserve adversarial tests with each optimization.  
**E4. Build reference SaaS and ERP/clinic apps with an independent application team.  
**E5. Publish stable application docs, migration guides, API compatibility matrix and LTS support policy.

### V3.12.1 Blocking dependencies

The current archive explicitly says RF16 executable no-rebuild artifact activation is open; RF11 lacks graph-generated executable dispatch; RF12 lacks signed executable-byte attestation; RF14 lacks live dual-database transaction testing; RF15 has a forgeable verified-principal construction gap; RF17 lacks complete cross-version schema/API/ABI qualification. The implementation sequence must respect these dependencies. Do not claim full D2 no-rebuild production support until RF16/RF11/RF12 and the security prerequisites are closed with native Rust and runtime evidence.

### V3.12.2 Suggested release milestones

| Milestone | Deliverable | Exit criterion |
|---|---|---|
| M0 — Architecture freeze | Three-layer ADR, package owners, one-framework public API contract | Approved owners/ADRs and no unreviewed dependency direction |
| M1 — Developer golden path | Three-layer generated app and CLI check/test/dev path | Clean-container app passes tests with no undocumented manual steps |
| M2 — D0 runtime evolution | Config/flags/routes/tenant overlays | Live process no-host-build proof, snapshot atomicity, rollback and tenant tests |
| M3 — D1 constrained execution | Policy/workflow plan compile and activate | Grammar/budget/simulation/compatibility and runtime activation tests |
| M4 — D2 module delivery | Signed WASM package load and dispatch | Unchanged host digest/process, full trust/ABI/budget proof and safe drain/rollback |
| M5 — Fleet runtime evolution | Durable multi-node generation rollout | Fencing, crash recovery, stale-node quarantine and observed convergence evidence |
| M6 — Enterprise qualification | DB, identity, tenant, jobs, DR, supply chain, SLO and reference apps | Mandatory gates passed on pinned supported platform matrix |
| M7 — Stable/LTS | Public API/ABI support window and release process | Independent team adoption, upgrade compatibility, operations and support readiness |

---

## V3.13. Acceptance criteria — measurable and non-negotiable

### Architecture and developer experience

- [ ] A clean generated application has exactly three documented application layers; every generated file has one clear owner and purpose.
- [ ] A normal application needs only the supported `keel` dependency; no application source imports private control, release, DB-driver or kernel implementation crates.
- [ ] Layer dependency guards prevent Interface -> concrete DB and Domain -> transport/framework concrete imports.
- [ ] The public API registry classifies every exported item as stable, experimental or deprecated with owner and compatibility window.
- [ ] `kelson new`, `dev`, `check`, `test`, `doctor` and `explain` work from a clean container and provide deterministic, actionable diagnostics.
- [ ] All public examples compile and their stated tests run in CI.
- [ ] At least one independent team delivers a reference app from the docs without bespoke maintainer intervention.

### No-rebuild and runtime generations

- [ ] D0/D1/D2/D3 classification fixtures cover supported extensions and adversarial path/manifest mismatches.
- [ ] Classification is not used as a trust/grant decision; production admission uses verified manifest, artifact and evidence.
- [ ] D0 config/route/flag/tenant update publishes a new coherent snapshot without host rebuild.
- [ ] D1 policy/workflow update passes bounded compiler, static analysis and simulation before activation.
- [ ] D2 module update verifies exact bytes, signature, trust, revocation, ABI, dependency closure and permissions before activation.
- [ ] A D2 update does not invoke host Rust compilation/linking and leaves the host executable/image digest unchanged.
- [ ] D2 route/operation bindings resolve to the exact loaded handler bytes and the runtime generation pinned by the execution context.
- [ ] D3 Rust/kernel/toolchain/native-provider changes always trigger the required build/release path.
- [ ] A missing observer, incomplete trace or observer disagreement never counts as a no-rebuild pass.
- [ ] Candidate failure leaves the active snapshot unchanged.
- [ ] New work pins the committed generation; in-flight work stays pinned to the old generation or is explicitly fenced/cancelled.
- [ ] Rollback creates a new monotonic generation and verifies current trust and compatibility.
- [ ] Process crash at each activation transition recovers to an authoritative, explainable state.

### Security and tenancy

- [ ] Untrusted code cannot construct `VerifiedPrincipal` or forge host execution context.
- [ ] Every sensitive operation rechecks current tenant membership, ownership, policy/grant and generation as required by its risk.
- [ ] PG and MySQL have separate live adversarial test suites with real least-privilege production-like roles.
- [ ] Tenant boundaries cover SQL, cache, object storage, search, jobs, workflows, events, idempotency, analytics, export and backup.
- [ ] WASM imports are default-deny, each operation is capability-checked, and all guest/host resource budgets are enforced.
- [ ] Secret values and sensitive PII do not leak in logs, traces, metrics, error payloads, manifests or crash reports.
- [ ] Key expiry, rotation overlap, revocation, root replacement and anti-rollback are tested.

### Reliability and operations

- [ ] Outbox/inbox, idempotency, scheduler, jobs, workflows and compensation are restart-safe and fenced under concurrent workers.
- [ ] Uncertain DB commit, network partition, duplicate event, lost lease, stale leader, old generation and control-plane restart are tested.
- [ ] Shutdown is bounded and waits for the tracked work it claims to drain; blocking work has a separate termination strategy.
- [ ] Backups have successful restore qualification with measured RPO/RTO.
- [ ] Rollout pause/abort/rollback uses observed SLOs and node state, not only command success.
- [ ] Every supported profile has dashboards, alerts, runbooks, capacity limits and named owners.

### Performance

- [ ] A reproducible minimal host and representative app baseline is published.
- [ ] Hot-path operations do not parse manifests, read files or perform unbounded remote lookups per request.
- [ ] No unbounded queue, pool, cache or retained-generation structure exists on critical paths.
- [ ] Load, burst, saturation, multi-tenant fairness and activation-under-traffic benchmarks are run on the supported platform matrix.
- [ ] Regressions beyond the agreed budget require an owner, explanation and time-bounded exception.
- [ ] Every optimization retains correctness, security and recovery tests; no benchmark disables production authorization or isolation.

### Release and supply chain

- [ ] Build inputs are pinned and provenance is generated from the actual build, not asserted from source metadata.
- [ ] SBOM and vulnerability/license policy are attached to every production artifact.
- [ ] Artifact signatures and update metadata validate against independent trust roots and key roles.
- [ ] Release promotion is immutable, auditable and environment-scoped.
- [ ] Rollback artifact retention and compatibility are proven before rollout.

---

## V3.14. Critical review — what must be challenged, not assumed

### Hidden assumptions

- That a single facade automatically creates a simple developer experience. It does not; the generated app structure, API ergonomics, CLI diagnostics, examples and stable contracts must also be simple.
- That a WASM sandbox makes a module safe. It limits guest capabilities, but host imports, memory outside the guest, CPU scheduling, data authority and supply chain still need controls.
- That no-rebuild equals zero downtime. It does not; generation admission, in-flight draining, capacity and fleet convergence determine availability.
- That config/policy changes are inherently safe because they do not compile. They can change authorization, tenant reachability, workflow invariants and data exposure.
- That PG and MySQL adapters are equivalent because they implement the same Rust traits. Their security and transaction primitives differ and need separate qualification.
- That a runtime snapshot alone solves rollout consistency. Durable control authority, per-node fencing, activation records, stale-node behavior and crash recovery are also required.
- That more abstractions, more crates or deeper inheritance make the framework more enterprise-grade. They can make ownership and debugging worse.

### Critical weaknesses in the current source baseline

1. **RF16 is still open:** `Eghil::prepare()` discovers manifests and compiles `PlatformGraph`/`ApplicationPlan`; it does not prove executable dynamic loading, automatic route-handler registration and serving dispatch from verified artifact bytes.
2. **Static app composition remains:** `your-app` still contains a compile-time module path, so its use does not demonstrate production no-rebuild.
3. **No-rebuild evidence is not green:** `conformance/evidence/zero-build-config-trace.json` is `UNVERIFIED`; it records that older compiler counts were derived from the classifier rather than observed. `conformance/evidence/zero-build-trace.json` is `not_run` because the kernel tracing layer did not complete. These are honest blockers, not successful proofs.
4. **The dev command is not yet the whole dev loop:** current `cmd_dev_classes()` reports reload classes, while the semantic analyzer contains classification/fingerprinting/scheduling logic that still needs end-to-end wiring and runtime acceptance.
5. **WASM ABI production profile needs closure:** the Component Model path is feature-gated; the current pinned Wasmtime version and enabled features need an explicit supported ABI matrix and component conformance evidence.
6. **Security prerequisite remains:** the P0 status identifies a forgeable `VerifiedPrincipal` construction gap; no module activation architecture can compensate for a forgeable execution identity.
7. **Native validation is still mandatory:** this archive snapshot records no available Cargo/rustc/rustfmt in the prior preflight; source guards/Python tests do not replace native compilation, DB execution, runtime trace or multi-node tests.
8. **The facade needs API governance:** broad re-exports can become accidental public API. Preserve usability but explicitly classify and version each surfaced item.

### Adversarial verdict

The strongest design is not “everything is dynamic.” It is **dynamic where data/plan/component contracts make it safe; native and deliberately rebuildable where host trust or runtime semantics change**. That reduces deploy risk and keeps hot paths fast without promising impossible semantics.

KELSON should win by making the safe path the easiest path: one facade, three application layers, generated contracts, transparent diagnostics, no-rebuild D0–D2 evolution, governed D3 releases, durable state and independent qualification. If those capabilities cannot be demonstrated in a clean external application, the framework is not yet enterprise-ready regardless of package count.

---

## V3.15. Source repository evidence reviewed

The following are source-derived facts from the Increment 18 archive, not external research claims:

- `framework/keel/src/lib.rs` describes `keel` as the published app-facing umbrella facade and a re-export surface; it exports an application prelude and a `Eghil` builder.
- `framework/keel/src/builder.rs` has `Eghil::application`, `configuration`, `discover_modules`, `with_provider`, `prepare`, and `run`. `prepare()` discovers manifests, compiles `PlatformGraph`, builds `ApplicationPlan` and boots the host.
- `docs/handbook/24-subsystem-integration-map.md` explicitly says that manifest discovery and plan construction do not prove executable module artifact loading or automatic route-handler registration.
- `docs/refactor/P0/RF16/README.md` explicitly marks executable no-rebuild loading open and defines the missing signed artifact index/resolver, digest/ABI/dependency/grant/revocation checks, loader boundary, generation closure, atomic activation, rollback and operator commands.
- `docs/handbook/12-control-plane-and-runtime-generations.md` defines immutable generation pinning, control-plane desired state and the distinction between runtime generation presence and full dynamic loading.
- `crates/kernel/src/lifecycle/resource_envelope.rs` declares D0–D3 trust tiers and resource kinds.
- `crates/build/src/planner.rs` classifies runtime data, constrained plans, sandboxed components and native compiled changes; unknown paths are conservative. Its path classifier remains a planning hint, not production authority.
- `automation/keel-analyzer/src/devloop.rs` describes the three-stage developer loop: classification, content snapshots/change detection and content-digested unit scheduling.
- `xtask/src/zero_build_trace.rs` defines a two-layer proof: `RUSTC_WRAPPER` plus OS-level Windows kernel process tracing. It refuses to treat one observer as a complete proof.
- `conformance/evidence/zero-build-config-trace.json` is marked `UNVERIFIED`; it withdraws earlier fabricated counts and lists missing host executable digest/build process proof.
- `conformance/evidence/zero-build-trace.json` is `not_run`; the report says the kernel tracing layer did not produce a trace.
- `platform/keel-wasm/Cargo.toml` pins the workspace Wasmtime dependency and makes `component-model` an optional feature.
- The workspace manifest pins `wasmtime = 36.0.19` with selected features; this must be reviewed as part of the module ABI/runtime matrix.
- `platform/keel-wasm/src/lib.rs` implements fuel/memory/deadline budgets, capability-aware guest calls, prepare/commit/drain lifecycle and optional component support. The host implementation documents fresh instance construction on each call.
- `examples/keel-host-demo/src/wasm_runtime.rs` contains a host-side WASM generation map and promotion/reload behavior in an example host; this is not, by itself, proof that the canonical `framework/keel` application host uses the full signed dynamic artifact path.
- The repository docs and implementation status preserve unresolved RF11/RF12/RF14/RF15/RF16/RF17 and native DB/runtime qualification blockers. No such blocker should be silently closed by this V3 design document.

## V3.16. External research references reviewed 29 November 2026

1. OWASP Application Security Verification Standard 5.0.0: https://asvs.owasp.org/ and https://asvs.owasp.org/downloads/
2. NIST SP 800-218 SSDF v1.1: https://csrc.nist.gov/pubs/sp/800/218/final
3. NIST SP 800-207 Zero Trust Architecture: https://csrc.nist.gov/pubs/sp/800/207/final
4. OAuth 2.0 Security Best Current Practice, RFC 9700: https://www.rfc-editor.org/rfc/rfc9700.html
5. HTTP Problem Details, RFC 9457: https://www.rfc-editor.org/rfc/rfc9457.html
6. OpenAPI Specification: https://spec.openapis.org/oas/ (versions include 3.2.1 as of the reviewed date)
7. SLSA 1.2 specification and provenance: https://slsa.dev/spec/v1.2/ and https://slsa.dev/spec/v1.2/build-provenance
8. The Update Framework (TUF) specification and metadata roles: https://theupdateframework.github.io/specification/latest/ and https://theupdateframework.io/docs/metadata/
9. WebAssembly Component Model FAQ and specification repository: https://component-model.bytecodealliance.org/reference/faq.html and https://github.com/WebAssembly/component-model
10. Wasmtime API and security documentation: https://docs.rs/wasmtime/latest/wasmtime/ , https://docs.rs/wasmtime/latest/wasmtime/struct.Config.html , https://docs.rs/wasmtime/latest/wasmtime/trait.ResourceLimiter.html and https://docs.wasmtime.dev/security.html
11. Rust Reference, external block ABI rules: https://doc.rust-lang.org/stable/reference/items/external-blocks.html
12. OpenTelemetry context propagation and semantic conventions: https://opentelemetry.io/docs/concepts/context-propagation/ and https://opentelemetry.io/docs/specs/semconv/
13. OpenFeature introduction and provider contract: https://openfeature.dev/docs/reference/intro/ and https://openfeature.dev/specification/sections/providers/
14. PostgreSQL Row Security Policies: https://www.postgresql.org/docs/current/ddl-rowsecurity.html
15. Tokio task lifecycle and TaskTracker: https://docs.rs/tokio/latest/tokio/task/ and https://docs.rs/tokio-util/latest/tokio_util/task/task_tracker/struct.TaskTracker.html

---

# Part V — Consolidated execution programme and release contract

## V.1 The implementation order is dependency-driven

The V4 W0–W16 programme is the controlling sequence. V5 developer-product work is not a second roadmap; it is mapped into the technical waves so the team does not build registries and marketplace infrastructure before the external developer golden path works.

| Master wave | Primary objective | Included DX work | Required exit evidence |
|---|---|---|---|
| W0 | Preserve baseline and establish truth | DX0 source audit and product inventory | Canonical Git HEAD, clean/dirty state, archive digest, toolchain, workspace/package graph, KF/RF traceability, test environment and evidence ledger |
| W1 | Ratify architecture and governance | DX0 command, package and public API contracts | Approved Kernel/Framework/Application ADRs, owners, dependency rules, command contract, product names and registry decisions |
| W2 | Minimize and qualify Kernel | Public contract prerequisite | Kernel TCB inventory, dependency allowlist, forbidden-edge checks, API/property/fuzz/compile-fail tests |
| W3 | Consolidate Framework contracts | DX1 facade foundation | One composition/lifecycle path, capability ownership, adapter contracts, public facade API registry |
| W4 | Deliver facade and external golden-path DX | DX1–DX5: `keel`, CLI core, project generator, API/worker blueprint, dev loop, check/doctor/test | Clean external app generated and built without KELSON repo paths or private crate imports |
| W5 | Identity, authentication and authorization | Security features available through supported APIs | Verified principal issuance, session/OIDC paths, authorization and grant tests, revocation and audit evidence |
| W6 | Tenant and data isolation | `kelson db`, migrations, DB integrations | Actual-provider tests; PG RLS and MySQL isolation separately qualified; cross-tenant negative tests across data surfaces |
| W7 | Durable transactional execution | Events, jobs, workflows, scheduler and testkit | Crash/duplicate/uncertain-commit tests, outbox/inbox, dedupe, ordering, leases/fencing, saga and scheduler evidence |
| W8 | No-rebuild D0/D1 | DX7 runtime update UX, change inspector | Host digest unchanged; constrained data/policy/workflow activation; snapshot/generation rollback verified |
| W9 | No-rebuild D2 | Extension tooling and package generation | Signed WASM/component artifact loading, ABI/WIT checks, sandbox limits, dispatch and hostile-module suite |
| W10 | Distributed serving/control | Fleet update and enterprise node operations | Node identity/incarnation, durable acknowledgements, fencing, partition/crash recovery and convergence proof |
| W11 | Release and supply chain | DX6 packaging, DX8 enterprise distribution foundation | Signed CLI/runtime/application/extension artifacts, SBOM, provenance, immutable registries, tamper/rollback/freeze tests |
| W12 | Observability and SRE | Runtime operations and deployment adapters | SLOs, health/readiness, redaction, alerts, runbooks, backup/restore, DR and incident exercise |
| W13 | Performance qualification | CLI/DX/runtime optimization | Reproducible cold/warm builds, start latency, throughput, p99, memory, CPU, allocations and resource-bound evidence |
| W14 | Enterprise reference applications | DX9 ecosystem only after foundations | SaaS, workflow, commerce, healthcare, identity/API and agent examples pass documented journeys |
| W15 | Compatibility and support lifecycle | Framework/CLI/blueprint/module upgrade UX | Version matrix, LTS/deprecation policy, upgrade planner, prior-release upgrade/rollback rehearsals |
| W16 | Independent production qualification | All user-facing and operational surfaces | Signed qualification dossier for exact release candidate, source, artifacts, config and environments |

### V.1.1 DX milestone crosswalk

| V5 milestone | Master wave mapping | Reason |
|---|---|---|
| DX0 Product contract/source audit | W0–W1 | Product interfaces must be grounded in current source and ratified architecture |
| DX1 Public facade | W3–W4 | Facade follows stable framework contracts and public API governance |
| DX2 CLI foundation | W4, distribution hardening in W11 | Build useful local commands before full installer matrix |
| DX3 Project generator | W4 | Generated application is the primary external-consumer proof |
| DX4 Developer loop | W4, D0–D3 integration W8–W9 | Local loop must classify changes honestly and invoke the correct safe action |
| DX5 Application capabilities | W4–W7 | Add packages, generate code, migrations and testkit on qualified capability contracts |
| DX6 Build/package/deploy | W11–W12 | Artifact provenance and operational deployment contracts must exist |
| DX7 No-rebuild product integration | W8–W10 | Must complete signed executable path and distributed activation evidence |
| DX8 Enterprise distribution | W11, W15 | Private/offline registries require release security and compatibility policy |
| DX9 Ecosystem/marketplace | After W16 foundation, initially limited beta | Do not create a marketplace before signing, revocation, support and moderation are mature |

## V.2 First external golden path (release blocker)

The first product milestone is not a marketplace, fleet manager or all-feature CLI. It is an independent, consumer-only application fixture.

**Golden-path test, executed on a clean machine with no KELSON source checkout:**

1. Install the signed KELSON CLI from an official distribution channel.
2. Verify the installed CLI signature, version and digest.
3. Run `kelson new sample-api --profile api`.
4. Verify the generated Cargo manifest does not contain local paths into the KELSON monorepo, unpinned Git branches or unpublished private crates.
5. Resolve dependencies using public crates.io or an explicitly configured customer mirror.
6. Build with the declared, pinned/supported Rust toolchain.
7. Run `kelson dev`; confirm startup, logs, health and graceful shutdown.
8. Add a first-party package/module through the supported developer flow.
9. Run unit, integration, contract and architecture tests.
10. Run the configured security checks and verify non-default security capabilities fail closed.
11. Build an immutable production artifact.
12. Verify digest, SBOM, provenance and signature independently.
13. Deploy to a clean container or target host without KELSON source access.
14. Run a supported framework upgrade and inspect the upgrade plan.
15. Demonstrate rollback or an explicitly documented irreversible migration behavior.
16. Qualify a D2 extension update with unchanged host binary digest.
17. Demonstrate that a D3 native-code change is not falsely reported as no-rebuild.
18. Run the application without a KELSON-hosted service unless the selected managed profile explicitly uses one.

All outcomes must be recorded with source revision, CLI/framework/runtime versions, target OS/architecture, toolchain, artifact digests, configuration, test environment and evidence links.

## V.3 Production release gates

### G0 — Source and evidence integrity
- Canonical revision and clean/dirty state recorded.
- Toolchain and build environment pinned.
- Baseline and KF/RF links reconciled.
- No inherited `PASS` without current evidence.

### G1 — Architecture and public contracts
- Layer ownership and dependency DAG approved.
- Kernel TCB bounded.
- Public API registry and compatibility policy current.
- No private implementation imports in generated consumer apps.

### G2 — Developer product
- CLI install, update and uninstall pass on supported operating systems.
- Generator templates compile and test from clean external directories.
- Commands have stable exit codes, JSON output, actionable errors and help.
- Docs examples are tested against release.

### G3 — Core framework behavior
- One lifecycle, composition and execution envelope.
- Typed contracts and scopes behave deterministically.
- Resource ownership and graceful shutdown tests pass.

### G4 — Identity, authorization and tenancy
- Verified principal cannot be forged by caller input.
- Default-deny policy and scoped grants demonstrated.
- Cross-tenant reads/writes fail across API, DB, cache, storage, jobs, events, search and administrative paths.

### G5 — Data and durable execution
- Actual supported databases tested, not only mocks.
- Migration expand/backfill/verify/contract paths tested.
- Outbox/inbox, idempotency, ordering, scheduler, workflow and saga recovery tested under crash/duplicate/uncertain commit.

### G6 — No-rebuild and extension security
- D0/D1/D2 artifact classes enforced independently of classifier.
- Signature, provenance, revocation, compatibility, grants and budgets checked before execution.
- Immutable runtime generation activation, pinning, drain and rollback proven.
- No-rebuild host digest and restart/interruption/convergence claims measured independently.

### G7 — Release/supply chain
- Separate build, signing, publication, control and serving authorities.
- SBOM, provenance and signatures verified.
- Tampering, rollback, freeze, key rotation, revocation and offline trust recovery tested.

### G8 — Operations and resilience
- Startup/readiness/shutdown, health, SLOs and alerts verified.
- Backup restore and disaster recovery exercised.
- Regional and multi-node failure behavior matches declared topology.
- Incident and rollback runbooks executed.

### G9 — Performance and capacity
- P50/P95/P99/P99.9, throughput, CPU, memory, allocations, DB/pool waits and queue age measured.
- Load, stress, soak and resource exhaustion tests pass agreed SLOs.
- Performance regression gates are reproducible on pinned infrastructure.

### G10 — Enterprise reference applications
- Reference journeys compile, run, test and deploy through public interfaces.
- Security and operational controls are exercised in realistic contexts.
- Application docs and deployment runbooks match observed behavior.

### G11 — Independent release approval
- All required gates have evidence and owners.
- Unresolved risks have accepted scope, compensating controls and expiry.
- Independent reviewers sign the release qualification dossier.

## V.4 Evidence status vocabulary

Use precise per-claim states; do not report one aggregate “production ready” percentage:

- `SOURCE_PRESENT`
- `STATIC_PASS`
- `UNIT_PASS`
- `INTEGRATION_PASS`
- `CONTRACT_PASS`
- `ADVERSARIAL_PASS`
- `FAULT_INJECTION_PASS`
- `CHAOS_PASS`
- `PERFORMANCE_PASS`
- `OPERATIONAL_PASS`
- `INDEPENDENTLY_REVIEWED`
- `PRODUCTION_QUALIFIED`
- `NOT_RUN`
- `BLOCKED`
- `FAILED`
- `RISK_ACCEPTED_WITH_EXPIRY`

Every result is scoped to exact code/artifact/version/environment. A static check cannot be promoted to an integration pass. A passing unit test cannot prove multi-tenant isolation, external DB semantics or distributed failover.

## V.5 Current-source revalidation rule

The prior planning documents cite Increment 18. Before code changes, W0 must re-open the latest canonical repository and regenerate:

- `git rev-parse HEAD`, worktree state and archive digest;
- Rust/Cargo version, target triples and linker identity;
- `cargo metadata --locked --format-version 1`;
- package/member/feature graph and public API inventory;
- architecture/dependency direction report;
- all KF/RF status and traceability evidence;
- test commands actually runnable in the environment;
- PostgreSQL/MySQL versions and native integration-test status;
- existing CLI/generator/template/package capabilities;
- D0–D3 definitions, current runtime activation call path and trace artifacts;
- no-rebuild source-to-runtime-to-evidence chain;
- documented gaps and contradictory status claims.

Old archive counts, old file status and past conversations are not a substitute for current HEAD evidence.

## V.6 Non-negotiable architecture outcomes

1. A developer builds independent applications; they do not clone the framework monorepo.
2. One supported `keel` facade is the default app dependency; advanced public crates are opt-in and governed.
3. Cargo manages Rust packages; the KELSON CLI orchestrates workflows and framework-specific capabilities.
4. Kernel remains small; the Framework owns reusable infrastructure and runtime; Application owns product intent.
5. Three layers are logical boundaries; modular monolith is the default process topology.
6. No-rebuild is constrained to qualified artifact classes and is never a bypass for security, migration or release controls.
7. Registries and marketplaces are built only after golden path, signing, compatibility and revocation are proven.
8. Production readiness is a qualification outcome, never a marketing label or feature count.

---

## Consolidation source map

This V6 document consolidates the following exact source artifacts present in the working directory:

| Source artifact | Contribution retained |
|---|---|
| `KELSON-ONE-FRAMEWORK-MODULAR-MONOLITH-MASTER-PLAN.md` | Original modular-monolith constitution, package/graph model, ownership, data/security/runtime principles, W0–W12 plan and qualification vocabulary; retained verbatim in Part III-A as reference-only source material |
| `KELSON-ONE-FRAMEWORK-ENTERPRISE-PRODUCT-SPEC-V2.md` | Application/product requirements, identity, tenancy, data, workflows, API, security, SRE, performance, testing, support, reference applications and appendices; preserved in the detailed retained requirements part |
| `KELSON-ONE-FRAMEWORK-ENTERPRISE-PRODUCT-SPEC-V3.md` and `KELSON-V3-ADDENDUM.md` | No-rebuild, D0–D3, runtime generations, WASM/ABI, developer loop, evidence and performance requirements; former three-layer terminology is reinterpreted under V6 |
| `KELSON-ONE-FRAMEWORK-MASTER-PLAN-V4-KERNEL-FRAMEWORK-APPLICATION.md` | Controlling Kernel → Framework → Application boundaries, migration disposition, W0–W16 roadmap, governance, risks and gates |
| `KELSON-LARAVEL-NEXTJS-STYLE-DEVELOPER-PRODUCT-MASTER-PLAN-V5.md` | Laravel/Next.js-inspired CLI, independent app generation, Cargo/facade, blueprints, package ecosystem, installers, build/deploy, registries and external golden path |

The original modular-monolith plan is retained verbatim in Part III-A rather than silently discarded. Its concepts are refined by V4/V6; the old roadmap is historical and Part V controls sequencing. The V4 main body and V5 developer-product section are the controlling refinements.

---

## Final engineering verdict

**Architecture direction: Strong, subject to ratification and implementation proof.** The product model is now coherent: a small Kernel, an enterprise-capable Framework, independent Applications and a Laravel/Next.js-grade developer journey, with a constrained no-rebuild runtime as a differentiating capability.

**Largest remaining risks:** kernel scope creep, facade instability, incomplete external-consumer path, executable signed-module loading/dispatch gaps, incomplete DB/provider qualification, distributed activation authority, migration safety, and a mismatch between declared and proven production readiness.

**Next work:** W0 current-source evidence refresh → W1 architecture/API/CLI contract ratification → W2 kernel TCB qualification → W3 framework contract consolidation → W4 external golden-path application. Do not begin marketplace, broad adapter proliferation or speculative distributed-service extraction before these gates pass.
