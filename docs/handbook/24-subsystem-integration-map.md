# 24. Subsystem integration map

This page connects the repository's major domains into concrete paths. Use it when tracing a feature from a user action to its storage, background work, release and operational evidence.

## 24.1 Application boot and request serving

| Step | Contract/owner | Implementation path | Consumer / connection |
|---|---|---|---|
| App-facing surface | `eghil` facade | `framework/eghil/src/lib.rs` | Application Cargo dependency |
| Builder | `Eghil` / `Eghil` | `framework/eghil/src/builder.rs` | Creates config/plan/host and serves router |
| Application host | `ApplicationHost`, `Host` | `platform/eghil-application-host` | Lifecycle and router composition |
| Lifecycle | `Provider`, `ServiceRegistry` | `platform/eghil-lifecycle`; `crates/application` | Ordered provider boot and service lookup |
| Config | `PlatformConfig`, `FrozenConfig` | `platform/eghil-configuration` | Config defaults/file/env and boot freeze |
| Manifest/graph | `ModuleManifest`, `PlatformGraph` | `platform/eghil-registry` | Application plan construction |
| Composition | ACM/resolver | `platform/eghil-composition`; `crates/application` | Module/provider/extension resolution |
| HTTP | Axum middleware/routes | `platform/eghil-http`; host app | Routes enter domain operation path |

**Current implementation boundary:** `Eghil::prepare()` now resolves manifests from the configured application root, compiles the `PlatformGraph`, derives the canonical `ApplicationPlan`, and attaches that plan to the application host before boot. This proves manifest discovery and plan construction, not executable module artifact loading or automatic route-handler registration. The example `your-app` still declares concrete modules statically; no-rebuild execution therefore remains a separate serving-artifact integration gate.

## 24.2 Identity and authorization connection

| Stage | Package | Responsibility |
|---|---|---|
| Principal/credential/session | `platform/eghil-identity`, `platform/eghil-sessions`, `platform/eghil-tokens` | Verify and manage identities/credentials |
| Context creation | `platform/eghil-context`, `platform/eghil-core` | Carry trusted principal, tenant, execution and revision context |
| Membership/tenant | identity and tenancy services, `platform/eghil-tenancy` | Check active relationship and tenant state |
| Scope | `platform/eghil-scopes` | Compute effective resource scope |
| Ownership | `platform/eghil-ownership` | Resolve resource owner relationship |
| Capability policy | `platform/eghil-policies` | Evaluate operation permission and revision conditions |
| Elevation/delegation | `platform/eghil-elevation`, kernel agent/delegation primitives | Govern bounded privileged/on-behalf-of access |
| Enforcement | engine + operation plan + DB adapters | Recheck at operation/resource boundary |

The transport creates a verified identity context; the operation requires policy; the adapter enforces database-side tenant rules. Each is an additional boundary.

## 24.3 Domain operation to database and event

```mermaid
flowchart TB
  ROUTE[HTTP / Job / MCP / Internal call] --> CTX[Verified ExecutionContext]
  CTX --> BUS[CommandBus / Query layer]
  BUS --> ENG[Execution engine]
  ENG --> POLICY[Policy + capability + scope checks]
  POLICY --> HANDLER[OperationHandler]
  HANDLER --> TX[Transaction / ExecutionUnit]
  TX --> REPO[Entity / Query / Repository contract]
  REPO --> ADAPTER[crates/adapters]
  ADAPTER --> DB[(PostgreSQL or MySQL)]
  TX --> OUTBOX[Transactional outbox]
  OUTBOX --> RELAY[Outbox relay / messaging adapter]
  RELAY --> CONSUMER[Durable inbox consumer]
  CONSUMER --> JOB[Job / workflow / notification]
```

Key packages include `platform/eghil-engine`, `platform/eghil-command`, `platform/eghil-query`, `platform/eghil-transaction`, `platform/eghil-entities`, `platform/eghil-events`, `platform/eghil-jobs`, `platform/eghil-scheduler`, `crates/adapters` and `crates/platform-services`.

## 24.4 Durable asynchronous processing

| Concern | Contract/engine | Persistence/infrastructure |
|---|---|---|
| Job definition/handler | `platform/eghil-jobs`, `crates/runtime` | SQL adapters and broker/queue integration |
| Lease/fencing | KF03/KF05 contracts and coordination | Database/Redis authority as configured |
| Outbox/inbox | `platform/eghil-events`, adapter/event contracts | PostgreSQL/MySQL outbox/inbox tables and publisher |
| Scheduler | `platform/eghil-scheduler` | Paired persistent scheduler migrations and job bridge |
| Workflow/saga | `crates/platform-services` workflows, `crates/application` | Durable workflow/job tables, compensation ledger and recovery operators |
| Notifications | `platform/eghil-notifications` | Consent ledger, provider adapter and delivery receipt |

The end-to-end guarantee requires all parts to be configured: a durable job contract without a worker authenticator is not a running worker; an outbox row without a publisher is not delivered; a schedule object without persistent occurrence uniqueness is not a multi-node scheduler.

## 24.5 Data services and adapter connections

| Capability | Contract package | Concrete adapter / current notes |
|---|---|---|
| Relational DB | entities/query/transaction and persistence ports | `crates/adapters` `postgres`/`mysql` features |
| Tenant DB routing | tenancy/context and adapter-kit | PostgreSQL RLS; MySQL schema/principal/pool path with incomplete consumers |
| Cache | `platform/eghil-cache` | memory/Redis adapters; tenant port path must be wired into consumers |
| Storage | `platform/eghil-storage` | local/MinIO and provider contract; production immutable object store qualification remains |
| Search | `platform/eghil-search` | in-memory reference; production search/vector provider requires ACL and deletion semantics |
| Realtime | `platform/eghil-realtime`, `platform/eghil-views` | WebSocket/SSE transport; user-specific authorization required |
| Notification | `platform/eghil-notifications`, `platform/eghil-repo-consents` | channel providers, consent and delivery receipt |
| Outbound HTTP | `platform/eghil-http-client`, connector services | timeout/retry/redaction and SSRF policy |

## 24.6 Module and WASM connection

```mermaid
flowchart LR
  AUTHOR[Module author] --> MAN[Module manifest]
  MAN --> VALID[Registry and graph validation]
  SRC[Guest source + SDK] --> ABI[Guest ABI / contract]
  ABI --> WASM[WASM artifact]
  VALID --> HOST[Application host]
  WASM --> VERIFY[Digest/signature/sidecar validation]
  VERIFY --> RUNTIME[WASM sandbox]
  HOST --> RUNTIME
  RUNTIME --> IMPORTS[Allowlisted host imports]
  IMPORTS --> OPS[Normal operations and policy]
```

A guest module's authority comes from the host imports and caller context, not from arbitrary permissions stated by the guest. The manifest and ABI have to agree with the actual module bytes.

## 24.7 AI/MCP connection

```mermaid
flowchart LR
  USER[Authenticated caller] --> AGENT[Agent runtime]
  AGENT --> MODEL[AiClient port/provider]
  AGENT --> TOOLS[Tool registry / ToolSpec]
  TOOLS --> OP[Command or Query]
  OP --> POLICY[Same authorization and tenant checks]
  POLICY --> HANDLER[Domain handler]
```

AI outputs are untrusted. Tool names/arguments are validated, and every invocation re-enters a normal governed operation. Do not grant the model direct credentials to DB, shell, file system or cloud control plane.

## 24.8 Release and activation connection

| Release/control stage | Primary packages/docs | Critical connection |
|---|---|---|
| Build and change plan | `crates/build`, automation tools | Source/inputs produce reproducible output digests |
| Release metadata | `crates/release` | Manifest binds artifact digests, dependencies and migrations |
| Signature/provenance | `crates/release`, `platform/eghil-integrity` | Verifier pins root, signer role and builder provenance |
| Deployment/install | `platform/eghil-deployment` | Verify package before mutation/install |
| Desired state/activation | `crates/control`, `platform/eghil-runtime-control` | Durable journal/lease/fence determines admissible generation |
| Data-plane snapshot | `platform/eghil-runtime-data-plane`, `crates/runtime` | In-flight work pins an immutable generation |
| Fleet trust | KF18–KF22 control/runtime docs | Serving identity/evidence is current and durably recorded |
| Encrypted artifact release | KF23 docs | Key-agent grants bind host/fleet/release/recipient key and one-time consumption |

## 24.9 Observability and audit connection

The Sentinel family consists of telemetry event/envelope and policy (`eghil-telemetry`, `eghil-pipeline`), bounded buffer/WAL (`eghil-buffer`), exporters (`eghil-export`), metrics (`eghil-metrics`), tracing (`eghil-tracing`), logs/runtime (`eghil-logging`) and audit schema/retention (`eghil-audit`, `eghil-integrity`). The event source should be classified/redacted before export. Security-critical state changes need durable audit semantics and cannot rely only on asynchronous best-effort logs.

## 24.10 Integration definition of done

A subsystem is genuinely integrated only when all applicable items are satisfied:

- contract is defined, documented and versioned;
- concrete provider is selected and wired in the host;
- configuration/secret/identity boundaries are established;
- failure/timeout/cancellation semantics are explicit;
- durable state and migrations exist where required;
- authorization/tenant constraints are enforced at the operation and data boundary;
- idempotency/replay/fencing is tested where retries or distributed ownership exist;
- telemetry/audit/health and operator runbooks exist;
- tests exercise real external services and relevant failure cases;
- release and rollback paths include the subsystem.

This is the difference between repository presence and a production integration.
