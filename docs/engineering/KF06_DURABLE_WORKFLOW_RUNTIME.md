# KF-06 — Durable Workflow Runtime and Saga Orchestration

**Contract:** `KF06-DURABLE-WORKFLOW-RUNTIME-v1`  
**Baseline:** 2026-11-21  
**Status:** IN PROGRESS — CONT-01 source candidate only; not accepted.

## 1. Why KF06 exists

The repository already contains a 14-state workflow state machine, a simple saga executor, and a type named `DurableWorkflowEngine` under `crates/platform-services/src/workflows/`. The existing engine stores instances in `RwLock<HashMap<Uuid, DurableWorkflowInstance>>`. That state is process-local; it is not durable across process restart and does not coordinate multiple workers or hosts.

The current checkpoint test simulates a runner restart in the same in-memory engine. It does not prove recovery after process loss. A step can perform an external side effect and then the process can fail before the checkpoint is written. Retrying the step may duplicate the side effect. Compensation is also executed directly from closures without a persistent compensation ledger, so a crash during compensation cannot be resumed safely.

KF06 turns the existing workflow primitives into a durable, versioned, multi-worker runtime. It must reuse the job lease, outbox/inbox, transaction and fencing work from KF03–KF05 rather than creating a second coordination system.

## 2. Objective

Provide durable workflow definition registration, instance lifecycle, step execution, checkpointing, timer/approval waiting, cancellation, saga compensation, recovery, and operational control for long-running business processes.

The system promises durable state transitions and at-least-once step dispatch. It does **not** promise exactly-once external side effects. Exactly-once claims are prohibited unless the external resource participates in a proven atomic protocol. Otherwise, steps must use idempotency keys, receiver-side fencing, or explicit reconciliation for uncertain outcomes.

## 3. Non-negotiable invariants

1. **Durable source of truth:** production workflow state, step ledger, compensation ledger, timers, approval decisions and event sequence live in a durable store. Process-local memory is only a test/reference adapter.
2. **Immutable definitions:** every instance pins `(workflow_name, definition_version, definition_digest, contract_schema_version)`. A new definition version never silently changes a running instance.
3. **Stable step identity:** recovery keys by stable `step_id`, not vector index or display name. Order is explicit and immutable within a definition version.
4. **Fenced execution:** only the current `(instance_id, tenant_scope, execution_generation, owner, lease_token)` may mutate workflow, step, compensation, timer or approval state.
5. **Resource-side fencing:** a step's protected database mutation validates the current fence inside the same transaction as the mutation. Cancellation by itself is not a fence.
6. **Intent before effect:** dispatch intent and idempotency identity are durable before invoking an external side effect. The effect result is recorded after the outcome is known.
7. **Ambiguous result:** timeout, process death, transport reset or lost acknowledgement after dispatch is `Indeterminate`, not an automatic retry. The system must reconcile or retry only through a proven idempotency contract.
8. **Atomic checkpoint:** step completion, output reference/hash, state transition and emitted workflow event are committed atomically. Domain changes and outbox events share the same unit of work where applicable.
9. **Durable compensation:** each compensation has its own stable ID, intent, idempotency key, attempts, outcome and fence. Compensation runs in reverse dependency order, with each successful result persisted before moving to the next item.
10. **No false rollback:** compensation is a new forward side effect, not a database rollback. Partial or ambiguous compensation is recoverable and may quarantine the workflow.
11. **Human approval:** approval is a persisted decision bound to a tenant, workflow instance, approval gate, policy version, authenticated principal, decision timestamp and idempotency identity. A caller-supplied display name is not authentication.
12. **Timer correctness:** timers use database/authoritative clock, are claimable through durable leases and are safe under duplicate delivery and clock skew.
13. **Tenant isolation:** tenant-scoped IDs, unique constraints, list/query paths, payload access, event streams, approvals and administrative actions enforce scope. Platform workflows use a separate explicit namespace.
14. **Bounded execution:** definitions, input/output payloads, step counts, fan-out, retries, compensation depth, timers, concurrency and history retention have explicit limits.
15. **Auditability:** state changes are append-only event records with actor/worker identity, generation, correlation/causation IDs and redacted structured metadata.
16. **Observable operations:** queue age, workflow age, step latency, lease loss, indeterminate outcomes, compensation backlog, approval age and timer lag are measured without high-cardinality labels.
17. **Replay safety:** replay is an explicit audited operation. It cannot mutate immutable history or bypass idempotency, tenant, approval, fencing or policy checks.
18. **Version compatibility:** rolling upgrades support pinned old definitions until their instances drain or are migrated through a reviewed, auditable migration.

## 4. Target architecture

```text
Definition Registry (immutable versions + digest)
                 |
                 v
Workflow API / Admission / Authorization
                 |
                 v
Workflow Instance Store <----> Append-only Workflow Event Log
                 |
                 v
Durable Dispatcher / Timer Wheel
                 |
                 v
Fenced Worker Claim (KF03 + KF05 authority)
                 |
                 v
Step Intent Ledger
                 |
       +---------+----------+
       |                    |
       v                    v
  Step Handler         External Adapter
       |                    |
       +------ Result ------+
                 |
                 v
Atomic Checkpoint + Outbox (KF04)
                 |
        Failure / Cancellation
                 v
Durable Compensation Ledger
                 |
                 v
Reverse-order fenced compensation and reconciliation
```

### 4.1 Storage aggregates

The physical schema is finalized in CONT-02/03 after index, isolation and migration review. The logical records are:

- `workflow_definition_versions`: immutable name/version/digest, schema version, registration state, compatibility and artifact references.
- `workflow_instances`: tenant/platform scope, pinned definition, input/output references, status, deadlines, execution generation/lease, schedule and timestamps.
- `workflow_steps`: stable step ID, ordinal, state, attempt, idempotency identity, input/output references, fence, timestamps and failure classification.
- `workflow_step_attempts`: append-only attempt history including intent, outcome certainty and redacted diagnostics.
- `workflow_compensations`: stable compensation ID, source step, reverse ordinal, idempotency identity, status, attempts, uncertainty and fence.
- `workflow_approvals`: gate, policy version, authenticated principal, decision, expiry, evidence reference and idempotency identity.
- `workflow_timers`: due time, timer kind, claim/lease state and generation.
- `workflow_events`: append-only per-instance sequence with event type, actor, correlation/causation and state version.
- `workflow_outbox`: durable wake-up/integration notifications committed with workflow state changes.

Payloads should be stored by bounded inline representation or encrypted blob reference. Never put credentials, raw secrets, unrestricted PII or unbounded binary payloads in workflow JSON columns or logs.

## 5. Execution protocol

### Step start

1. Claim an eligible instance using database time and a fenced execution lease.
2. Verify tenant scope, pinned definition digest, hard deadline, retry budget and current state.
3. Atomically create a step attempt and durable `DispatchIntent` with a stable idempotency identity.
4. Dispatch to a registered handler for the pinned definition version.
5. The handler must pass the execution fence to protected adapters and use idempotency for external effects.

### Step completion

1. Classify the result as `Succeeded`, `RetryableNotAccepted`, `PermanentNotAccepted`, or `Indeterminate`.
2. For success, atomically persist result/reference/hash, mark the attempt and step complete, advance instance cursor/state, append event and enqueue outbox wake-up.
3. For proven not-accepted outcomes, apply bounded retry policy and jitter.
4. For uncertain outcomes, park the step as `Indeterminate`; do not blindly execute again.

### Compensation

1. Freeze forward dispatch and create a compensation plan from completed/reversible steps.
2. Execute compensations in reverse dependency order, not merely reverse array order when the graph has dependencies.
3. Persist compensation intent before the external call.
4. Require stable idempotency and current fencing for each compensation.
5. Persist each success before advancing. Unknown outcomes enter `Indeterminate` and require reconciliation.
6. Failed or unsafe compensation moves the workflow to `Quarantined` with operator-owned recovery evidence.

## 6. Increment plan

### CONT-01 — Baseline audit and reference-engine safety

- Forensically inspect all existing workflow/saga code and P14.3 references.
- Correct the false durability claim in the current in-memory engine documentation.
- Prevent duplicate same-process execution of one instance.
- Quarantine cancellation/panic while a side effect may be in flight.
- Validate workflow names, step identity/order, checkpoint shape and lifecycle admission.
- Prevent automatic execution while awaiting approval or before a timer is due.
- Add adversarial tests for duplicate runners, cancellation, terminal replay, approval and malformed definitions.

### CONT-02 — Canonical workflow contracts and immutable definition registry

- Define stable workflow/step/version IDs, state/event enums, outcome certainty, typed errors and bounded policy types.
- Define `WorkflowRepository`, `WorkflowDefinitionRegistry`, `WorkflowExecutionLease`, `StepAttemptStore`, `CompensationStore`, `ApprovalStore`, `TimerStore` and `WorkflowEventStore` ports.
- Add schema/digest canonicalization and compatibility rules.
- Define append-only state transition and optimistic version contracts.
- Specify idempotency-key derivation and payload-size/serialization budgets.

### CONT-03 — PostgreSQL/MySQL durable persistence

- Add forward and reversible migrations where supported.
- Implement instance, definition, step, attempt, event, approval, timer and compensation storage.
- Add database-clock atomic claims, exact owner/token/generation/expiry predicates and tenant isolation.
- Commit checkpoints, workflow events and outbox intent atomically.
- Verify query plans, unique constraints, lock order and migration/rollback safety.

### CONT-04 — Dispatcher, worker lifecycle and integration

- Implement bounded dispatcher with leases, renewal, heartbeats, deadlines, jitter and backpressure.
- Integrate KF03 job leases and KF05 durable fencing authority; no parallel lock implementation.
- Integrate KF04 outbox/inbox for wakeups and external events.
- Add handler registry pinned to immutable definition versions.
- Add graceful drain, process crash, retry, cancellation and stale-worker behavior.

### CONT-05 — Saga compensation, approval and timers

- Persist compensation plan/attempt/results and support reverse dependency ordering.
- Add indeterminate outcome reconciliation and manual repair workflows.
- Add authenticated, policy-bound approval gates with dual-control support where configured.
- Add durable timers, event waits, cancellation and suspension/resumption semantics.
- Define bounded replay and operator break-glass with immutable audit trails.

### CONT-06 — Security, resilience, performance and operations

- Run tenant/platform adversarial isolation tests and authorization matrices.
- Run multi-process race, process-kill, network-partition, DB failover and broker-ack-loss chaos.
- Benchmark creation/claim/step/checkpoint/timer/compensation throughput and p50/p95/p99 latency.
- Add metrics, traces, dashboards, alerts, runbooks, SLOs and ownership.
- Run retention, backup/restore, migration, mixed-version rollout and replay drills.

### KF06-FINAL — Release acceptance

- Native build/feature matrix, formatting, Clippy, unit/integration/doc tests pass.
- PostgreSQL and MySQL clean-install/upgrade/rollback suites pass on pinned supported versions.
- Multi-worker crash, retry, indeterminate reconciliation and compensation recovery matrix passes.
- Tenant/platform authorization, payload privacy, approval, replay and key-rotation review passes.
- Performance/chaos evidence, dashboards, alerts, SLOs, runbooks, canary and rollback approvals retained.
- Immutable evidence bundle signed by release owner. Until then KF06 is NOT ACCEPTED.

## 7. Explicit non-goals and prohibited claims

- No exactly-once claim for arbitrary external side effects.
- No assumption that an in-memory map or local mutex is durable or cluster-safe.
- No automatic replay after uncertain external effect without idempotency or reconciliation.
- No compensation presented as rollback or guaranteed restoration.
- No mutation of a running instance's definition version in place.
- No user-visible success before durable commit.
- No production acceptance based only on source guards or generated tests.
