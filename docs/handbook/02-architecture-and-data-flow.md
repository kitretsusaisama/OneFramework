# 2. Architecture, planes and end-to-end data flow

## 2.1 High-level architecture

```mermaid
flowchart TB
  DEV[Application and module code] --> FACADE[framework/eghil: public facade]
  FACADE --> HOST[ApplicationHost and application composition]
  HOST --> REG[Manifest and PlatformGraph validation]
  REG --> PLAN[ApplicationPlan and middleware catalog]
  PLAN --> ENGINE[Runtime execution and generation context]
  ENGINE --> SEC[Identity, tenant, scope and policy contracts]
  ENGINE --> DOMAIN[Command / query / event / job handlers]
  DOMAIN --> PORTS[Repository, transaction, cache, storage, search ports]
  PORTS --> ADAPTERS[PostgreSQL / MySQL / Redis / storage / external adapters]
  DOMAIN --> ASYNC[Outbox / inbox / jobs / scheduler / workflow]
  ASYNC --> ADAPTERS
  ENGINE --> OBS[Telemetry, audit, metrics and tracing]
  CTRL[Control plane: desired state, rollout, activation, fleet trust] --> GEN[Immutable runtime generations]
  GEN --> ENGINE
  RELEASE[Release manifests, signature and provenance] --> CTRL
```

This is a conceptual map of the major responsibilities. It is not a single compiled call graph. The repository has multiple generations of package structure: the `crates/*` umbrella packages coexist with granular `platform/eghil-*` packages and `framework/eghil`. The package catalogue identifies each checked-in workspace member.

## 2.2 Main architecture layers

### A. Public framework surface

`framework/eghil` is a re-export facade. The source intentionally exposes application ports, contracts and application-facing types, and avoids pulling concrete database engines and operator-only internals into normal applications. Its API tier registry is `platform/eghil-contracts/api-registry.toml`.

The facade exposes the `Eghil`/`Eghil` builder, `ApplicationHost`, configuration, execution context, error and identity primitives, policy, HTTP primitives, registry/plan types, jobs/events, storage/search, sessions/tenancy, views and WASM. AI exports require `experimental-ai`; realtime forwards to an optional view transport feature. Default facade features are empty.

### B. Kernel and contracts

`crates/kernel` and several granular `platform/eghil-*` packages contain small primitives and contracts: IDs, identity types, errors, clocks, deadlines, canonical digests, domain traits, extension contracts, authorization ports and lifecycle concepts. The kernel deliberately avoids external service clients and web frameworks.

### C. Application and composition

`crates/application`, `platform/eghil-application-host`, `platform/eghil-lifecycle`, `platform/eghil-registry` and `platform/eghil-composition` cover providers, lifecycle, manifests, module resolution, graph validation and application plans. The application host is the canonical public boot carrier over lifecycle services.

### D. Runtime execution

`crates/runtime`, `platform/eghil-engine`, command/query/transaction packages, `platform/eghil-runtime-data-plane` and related contracts own dispatch, request and job execution, operation plans, generation pinning and WASM runtime interactions.

### E. Platform services and infrastructure

`crates/platform-services` and granular platform packages cover identity, tenancy, authorization, configuration, persistence contracts, events, jobs, workflows, search, cache, storage, notification, realtime, AI and observability. `crates/adapters` supplies concrete infrastructure implementations behind those contracts.

### F. Control and release

`crates/control`, `platform/eghil-runtime-control`, `platform/eghil-deployment` and `crates/release` handle desired-state management, activation authority, fleet coordination, rollout, release manifests, signatures, provenance and compatibility. They are distinct from serving request handlers.

### G. Tooling and evidence

`tooling/`, `automation/`, `conformance/`, `tests/`, `fuzz/`, `scripts/`, `docs/`, `specs/` and `runbooks/` support generation, CLI interaction, static architecture checks, fixtures, fault testing, security tests and operations.

## 2.3 Control plane versus data plane

The **control plane** makes and records decisions about what should run: application/release metadata, desired runtime generation, fleet membership, activation, admission leases, trust policy, rollout state and rollback intent.

The **data plane** executes requests and jobs under the generation and policy already admitted for that operation. It should not independently invent desired state or bypass the control-plane fencing authority.

```mermaid
flowchart LR
  OP[Operator / CI] --> CONTROL[Control plane]
  REL[Verified release] --> CONTROL
  CONTROL -->|desired generation + fence| NODE[Serving node]
  NODE -->|admitted snapshot| DATA[Data plane]
  CLIENT[Client request] --> DATA
  DATA --> DB[(Database / adapters)]
  DATA --> OBS[Audit and telemetry]
  DATA -->|health and observed state| CONTROL
```

A control-plane decision is not complete merely because a command was accepted. The operator needs durable commit evidence, serving-node acknowledgement, generation/fence comparison and an observed-state report. KF17–KF22 documents progressively build this authority and trust chain.

## 2.4 Standard request path

A typical request path is:

1. **Transport admission:** HTTP listener and edge controls bound body size, headers, connection/concurrency and timeouts.
2. **Authentication:** a credential/session/token/mTLS mechanism verifies the actor and yields a trusted principal.
3. **Tenant selection:** a tenant is selected only within the set bound to that verified credential. A header may be a selector/hint; it is not proof of tenant membership.
4. **Context construction:** immutable or versioned execution context carries principal, tenant, scopes, authorization revision, feature revision, module/runtime generation, correlation/operation identifiers and deadlines as applicable.
5. **Policy decision:** operation capability, membership, ownership, scope, status, feature and policy conditions are evaluated using current policy revision semantics.
6. **Dispatch:** command/query or route handler is resolved through the application/operation registry.
7. **Execution:** the handler receives context and a transaction/unit-of-work boundary appropriate to the operation.
8. **Persistence:** adapters enforce database-principal, RLS/tenant binding, constraints and transaction boundaries.
9. **Side effects:** durable outbox intent is committed with mutations; workers later deliver it with idempotency and fencing.
10. **Evidence:** audit/telemetry/traces/metrics capture the operation under redaction and retention policy.

Not every example composes every stage. For example, `examples/eghil-example-reference` intentionally uses in-memory stores to demonstrate the operation path, while `your-app/apps/api` demonstrates a tenant-guarded PostgreSQL pool and explicitly rejects missing verified tenant context.

## 2.5 Module and operation path

```mermaid
sequenceDiagram
  participant Boot as ApplicationHost
  participant Reg as Registry / graph compiler
  participant Engine as Execution engine
  participant Auth as Policy engine
  participant Handler as Domain handler
  participant Store as Data adapter
  participant Outbox as Outbox relay
  Boot->>Reg: Load/validate module manifests
  Reg-->>Boot: Valid graph + ApplicationPlan
  Boot->>Engine: Register providers and operation handlers
  Engine->>Auth: Evaluate capability/context
  Auth-->>Engine: Allow or deny
  Engine->>Handler: Execute with verified context and unit of work
  Handler->>Store: Persist mutation
  Handler->>Outbox: Record event intent in same unit of work
  Store-->>Engine: Commit result
  Engine-->>Boot: Return operation result
  Outbox->>Store: Claim and publish pending event
```

The sequence is the intended durable path. An in-memory example can demonstrate handler behavior without proving DB atomicity or distributed delivery.

## 2.6 Failure boundaries

- If authentication or tenant context is missing, protected access must reject; do not silently derive tenant from an untrusted header.
- If authorization state is stale or revisions do not match, the operation must be rejected or re-evaluated according to the contract; do not continue on an old allow snapshot without its validity conditions.
- If the transaction fails, mutation and its transactional outbox record must not split.
- If event publication becomes uncertain, use publisher certainty, inbox idempotency and durable recovery records rather than blindly retrying side effects.
- If a worker loses its lease/fence, it must not continue committing protected effects.
- If a runtime generation changes, each in-flight request remains bound to the generation it entered with; new requests must observe the currently admitted generation.
- If release or trust evidence cannot be verified, do not activate or decrypt via fallback paths.

## 2.7 Architecture maturity note

The repository architecture is broad and layered, but the current KF-01 analyzer reports policy drift: 22 dependency-policy blockers, 181 warnings, zero recorded accountable owner coverage and zero approved canonicality coverage. The constitution and ADR material must not be described as fully ratified until the architecture governance workflow closes those decisions. See `docs/architecture/constitution/v2/README.md` and [qualification status](16-testing-and-qualification.md).
