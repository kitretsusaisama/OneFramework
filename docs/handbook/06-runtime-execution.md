# 6. Runtime execution: commands, queries, transactions, jobs and workflows

## 6.1 Execution model

EGHIL separates the intent to perform an operation from the transport that invoked it. HTTP routes, scheduled jobs, internal calls and MCP tools should converge on a governed operation path where possible. The execution engine receives a plan and execution context, evaluates access requirements, invokes a handler and coordinates transaction/idempotency behavior through ports.

Core concepts include:

- **ExecutionContext:** principal, tenant and other verified execution attributes plus revision/correlation/deadline context.
- **ExecutionPlan:** identifies the operation, kind/profile, required capabilities and execution policy.
- **OperationHandler:** implements the operation logic.
- **ExecutionUnit / unit of work:** mutation and outbox recording boundary for the operation.
- **Authorization port:** checks whether the current context can perform the planned operation.
- **Backend and idempotency store:** coordinate transactional persistence and duplicate-request handling.

`platform/eghil-engine`, `platform/eghil-command`, `platform/eghil-query`, `platform/eghil-transaction` and `crates/runtime` contain the granular and umbrella runtime paths. The exact production composition is host/application-specific.

## 6.2 Command path

A command changes state. Examples: `appointments.book`, `orders.pay`, `orders.issue_invoice`, `patients.update`. A command should be treated as an externally visible state transition with policy and idempotency semantics.

A robust command path:

1. Parse and validate input.
2. Authenticate actor and establish the trusted principal and tenant.
3. Resolve operation and load current required context.
4. Evaluate capability plus resource scope, membership, ownership and any conditional policy.
5. Reserve/validate idempotency key when retries are possible.
6. Begin the transaction/unit of work.
7. Load aggregate/current version and enforce invariants.
8. Apply state transition and record mutation/event intent.
9. Persist domain changes plus outbox records atomically.
10. Commit and return a result with stable operation/correlation identifiers.

Never publish a side effect before the database transaction that authorizes it is committed. Never make a client retry perform a second payment/book/reservation because the first response was lost.

## 6.3 Query path

A query reads state but should still enforce identity, tenant and data-access policy. A query is not automatically safe because it is read-only; it can leak sensitive records or metadata. Query contracts should define allowed filters, sort keys, pagination, projection fields, tenant scope and data classification. The query package includes select/insert/update/delete and window/query-expression primitives; the data adapter determines which operations are supported and how they map to each database dialect.

Use a read model when response shape, performance or domain read isolation justifies it. Keep materialized read-model refresh, deletion propagation, legal holds and lineage in a governed service path rather than introducing untracked background writes.

## 6.4 Transaction and idempotency semantics

Transaction contracts describe isolation and lock behavior while SQL-specific implementations live in adapters. The platform has explicit helpers for advisory locks and `FOR UPDATE` locks, durable idempotency and conditional mutation/CAS paths.

For each command, define:

- what constitutes the same logical request;
- the idempotency key scope (principal/tenant/operation/resource as appropriate);
- the request fingerprint/canonical payload;
- the result retained for replay;
- expiry and cleanup policy;
- what happens after an uncertain commit;
- whether a conflict is retriable, terminal or requires reconciliation.

A network timeout after COMMIT does not mean the transaction rolled back. Use a durable receipt/lookup/recovery strategy. KF11 and KF13 records detail transactional idempotency and uncertain-commit recovery.

## 6.5 Transactional outbox and durable inbox

The outbox atomically stores the event intent with the business mutation. A relay claims pending records using durable leases/fences and publishes with a delivery identifier. The consumer inbox deduplicates delivery and sequences messages where aggregate ordering is required.

```mermaid
flowchart LR
  CMD[Command] --> TX[DB transaction]
  TX --> ROW[Business row / aggregate]
  TX --> OB[Outbox row]
  OB --> RELAY[Leased relay]
  RELAY --> BUS[Broker / external publisher]
  BUS --> CONSUMER[Consumer]
  CONSUMER --> INBOX[Durable inbox dedupe + ordering]
  INBOX --> EFFECT[Consumer transaction / effect]
```

The system must handle publisher acknowledgement uncertainty, duplicate deliveries, out-of-order events, lease expiry, relay restarts and poison messages. Use dead-letter/recovery workflows and preserve auditability. Do not assume “exactly once” delivery across an arbitrary broker; the practical design is durable intent plus idempotent effects and reconciliation.

## 6.6 Jobs, leases and fencing

Jobs are durable executions, not merely entries in a transient in-memory queue. A worker claims a job using a lease/claim token and fencing generation. It renews while active, checks authority before protected state transitions, records outcomes and acknowledges completion. A job that has lost its lease or sees a newer fencing token must not continue writing as though it still owns the work.

Workers need:

- authenticated bootstrap and a job claim broker;
- bounded claim batch and concurrency;
- claim lease/heartbeat and renewal logic;
- deadline and cancellation propagation;
- handler registry and version compatibility;
- idempotent side-effect rules;
- retries/backoff/dead-letter semantics;
- drain and restart handling;
- metrics for claim age, lease loss, retries, failures and queue depth.

**Current gap:** the root README and KF10 notes say the worker fails closed until production `WorkerAuthenticator`/`JobClaimBroker` bootstrap is configured. Do not start a worker with a permissive local fallback in production.

## 6.7 Scheduler

Recurring schedules should produce durable, unique occurrences which enqueue jobs with stable identifiers. Scheduler state must include next occurrence, lease/fence, misfire policy, schedule version and ownership. Process-local schedules are not a distributed scheduler. KF13 adds PostgreSQL/MySQL scheduler persistence source, stable job IDs, fencing and bounded misfire handling; live DB and process-restart qualification still matters.

## 6.8 Durable workflows and sagas

The workflow runtime models multi-step work with durable checkpoints and restart semantics. A workflow definition/version is pinned for the life of a running instance. A step transition must be atomic with the durable record that makes the next step eligible. Saga compensation is a separately recorded operation, not an assumption that a distributed transaction can roll back external side effects.

Important workflow features represented in the source/docs include:

- immutable workflow definitions and version pinning;
- durable job bridge and step/lease state;
- approval operations and expiry;
- timer deadlines and event-wait signals;
- compensation ledger and supervised compensation runner;
- operator recovery proposals, approvals and execution claims;
- crash/restart and duplicate-delivery recovery.

Review `docs/engineering/KF06_DURABLE_WORKFLOW_RUNTIME.md` and the KF06 runbooks before operating workflow recovery. Recovery must be authenticated, reason-coded, bounded and fenced; operators should not edit workflow state directly in SQL.

## 6.9 Scheduled and asynchronous user-visible behavior

A user who starts a process that continues asynchronously should receive a durable operation/request identifier, a state view and a clear terminal outcome. A timeout should not be shown as a failure if the system is in an uncertain state. The user-facing application should distinguish queued, running, waiting for approval, retrying, completed, failed, cancelled and requires operator review—using only states the current API actually exposes.
