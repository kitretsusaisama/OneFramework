# 1. Project overview and terminology

## 1.1 What KELSON is

KELSON is a software platform workspace whose center is a Rust application framework. It provides contracts and implementations for application composition, identity, authorization, tenancy, request handling, domain execution, persistence ports, jobs, events, workflows, storage, search, notifications, realtime communication, observability, modular extensions, runtime activation and release trust.

The repository uses **KEEL** for the core framework/facade naming in package and crate identifiers. The public application crate is `keel` (`framework/keel`); the root `Kelson` builder is an alias over `Keel`. The repository therefore contains both brand-level KELSON names and Rust package names beginning with `keel-`. They refer to the same project family, not two independently deployable products.

KELSON is not itself one end-user business application. It is the foundation from which applications are built. The checked-in examples include appointments, orders, OAuth2, a host demo, a worker and a multi-tenant SaaS example. The current `your-app/` tree is a sample consumer workspace with a patient module.

## 1.2 What the platform is intended to provide

- **Application development:** a public facade, boot host, configuration, providers, routes, manifests and module contracts.
- **Execution:** request, command, query, transaction and runtime invocation paths with context and policy checks.
- **Data and integration:** repository/data contracts and adapters for relational databases, Redis, storage and outbound integrations.
- **Identity and governance:** principals, actors, sessions, memberships, credentials, ownership, scopes, capabilities, policy revisions and time-bounded elevation.
- **Asynchronous work:** durable jobs, leases, outbox/inbox, scheduling, workflow state machines and saga compensation.
- **Modularity:** package manifests, graph validation, guest SDK and sandboxed WebAssembly modules.
- **Enterprise control:** desired state, runtime generations, activation fencing, serving fleet membership, trust enrollment, rollouts and rollback.
- **Release integrity:** release manifests, signatures, provenance, SBOM policy, compatibility validation and installation helpers.
- **Operations:** telemetry pipelines, metrics, tracing, audit models, CLI commands, test fixtures and conformance guards.

The intended end-to-end relationship is: a developer defines a domain operation; the application composes and exposes it; a verified request identity and tenant context reach the execution engine; policy authorizes the operation; data mutations and outbox intent commit through adapters; asynchronous workers deliver follow-on work; telemetry and audit record the operation; release and control-plane components manage the code and runtime lifecycle.

## 1.3 Who uses KELSON

| Role | Main interaction | Relevant systems |
|---|---|---|
| Application developer | Builds API/web/worker applications, defines providers and routes, configures adapters | `keel`, application host, configuration, HTTP, runtime and adapter packages |
| Domain/module developer | Implements business operations and contracts, package/module manifest, tests | command/query/transaction contracts, registry, module SDK, WASM runtime |
| Integration developer | Supplies a concrete database/cache/storage/identity/notification provider | adapter contracts and `crates/adapters` |
| AI/tool developer | Defines constrained tools and agent behavior | AI client, tool, agent and MCP packages; `experimental-ai` feature |
| Platform engineer | Manages deployment plans, immutable generations, serving nodes and fleet policy | `crates/control`, runtime control/data plane, deployment and release packages |
| Operator/SRE | Runs migrations, starts services, manages trust/keys, monitors and recovers | CLI, adapters, runbooks, telemetry, release and security systems |
| End user | Uses the business application built on KELSON | Application-specific UI/API, identity and domain operations |

KELSON does not prescribe one universal user interface or business workflow. Authentication screens, dashboards, customer booking journeys, billing pages and admin consoles are application concerns built using the framework.

## 1.4 Design principles visible in the source

1. **Ports before engines.** Application-facing crates depend on contracts; concrete database engines and operator internals are intentionally not re-exported from the `keel` facade.
2. **Small trusted foundation.** `crates/kernel` describes itself as a pure foundation without database clients, HTTP frameworks, cloud SDKs or async runtime dependencies.
3. **Context is authority-bearing.** Principal, tenant, authorization revision, scope and other execution context must be established by trusted authentication/host paths, not copied from arbitrary request fields.
4. **Policy is separate from resource ownership.** Scope and ownership represent different checks; neither is a substitute for authentication or capability authorization.
5. **Durable work has explicit state.** Jobs, leases, events, workflow transitions, replay receipts and recovery records require durable and fenced transitions where their guarantees demand them.
6. **Feature-gated surfaces stay opt-in.** Optional AI, realtime, database, hardware-attestation and encrypted-artifact capabilities have explicit feature boundaries.
7. **Evidence is separate from implementation.** A source implementation, static guard, unit test, database test and production qualification are different evidence levels.

## 1.5 What KELSON is not (today)

- It is not a verified drop-in replacement for every behavior of Laravel or another framework.
- It is not a managed cloud platform with all cloud providers wired and qualified.
- It is not safe to assume every declared adapter is a fully implemented production integration.
- It is not accurate to call the no-rebuild workflow complete merely because runtime generations and a WASM loader exist. The full candidate-to-startup-and-hot-activation path must be integrated and evidenced.
- It is not accurate to call KF23 encrypted-core production-ready; the current state and blockers are documented separately.

## 1.6 Source-of-truth hierarchy

When documentation and code disagree, investigate in this order:

1. Executable implementation and current tests for the specific path.
2. Current package manifests, feature declarations, schema/migrations and machine-enforced policy.
3. Current approved ADR/specification and package ownership record.
4. Operational runbook and current implementation/qualification report.
5. Handbook narrative, comments and historical reports.

Historical notes can be valuable, but an old report can describe a superseded state. Record the source revision and date whenever a verification result is used for an operational decision.
