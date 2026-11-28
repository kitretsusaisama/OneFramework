# KF06 CONT-02 — Canonical workflow contracts and immutable definition registry

**Status:** source implementation candidate; native/runtime qualification not executed.  
**Scope:** typed workflow contracts, canonical definition manifests, immutable definition registration and durable adapter ports.  
**Boundary:** this increment does not implement PostgreSQL/MySQL persistence or distributed dispatch; those are CONT-03/04.

## 1. Contract model

The implementation adds `workflows/contracts.rs` and `workflows/definition_registry.rs`.

### Stable identity types

- `WorkflowId`, `StepId`, `HandlerKey`, `WorkflowEventType`, `TimerKind`, `WakeupReason` and `FailureClass` are bounded lowercase ASCII identifiers.
- Tenant and principal identities reuse Kelson's kernel `TenantId` and `PrincipalId`; they are not duplicate string IDs.
- `WorkflowInstanceId` and `AttemptId` are UUIDv7 identifiers.
- `DefinitionVersion`, `RunGeneration`, `InstanceVersion`, `EventSequence` and `FenceGeneration` are distinct non-zero types. Deserialization uses validated conversions, so JSON cannot construct zero values by bypassing constructors.
- `DefinitionDigest` is a validated 64-character lowercase SHA-256 hex value.

Logical `RunGeneration` is deliberately different from `FenceGeneration`. A reviewed new run/replay advances the former; every new durable execution lease advances the latter. A stale process cannot use a larger logical run value to bypass resource fencing.

## 2. Immutable definition manifest

`WorkflowDefinitionManifest` records:

- stable workflow ID and immutable positive version;
- workflow schema version and canonicalization version;
- compatibility declaration (metadata only; it does not authorize in-place migration);
- runtime and parallelism bounds;
- input/output JSON schema metadata;
- ordered stable step IDs, handler keys, optional compensation handler keys, dependencies, timeouts and retry policy.

Definition validation enforces:

- 1–1,024 steps and contiguous ordinals;
- unique stable step IDs;
- known, unique, backward-pointing dependencies and an acyclic graph;
- maximum dependency/fan-out bounds;
- bounded timeout, total runtime, retry count, retry delay and jitter;
- canonical ID alphabet and size;
- canonical manifest size of at most 256 KiB.

### Digest algorithm v1

`canonicalization_version = 1` means recursively sort JSON object keys lexicographically, preserve array order, and serialize scalar values/numbers through `serde_json` before computing SHA-256. A future canonicalization change must use a new version; the algorithm must not silently change underneath registered versions. This is Kelson's explicitly versioned serialization contract, not a claim that the current implementation is a full RFC 8785/JCS implementation.

The digest covers the entire validated manifest, never a Rust function pointer or deployment-local closure. It does not attempt to hash Rust closures or code bytes. Executable handlers are referenced by stable `HandlerKey`; CONT-04 will resolve them through an immutable handler registry pinned to the registered definition reference.

## 3. Registry semantics

`WorkflowDefinitionRegistry` supports registration and exact-reference lookup. The key is `(scope, workflow_id, version)`:

- first registration inserts the immutable manifest and digest;
- same key + same digest is idempotent;
- same key + different digest is a hard `DefinitionVersionConflict`;
- lookup requires an exact matching scope, workflow ID, version and digest;
- platform and tenant definitions occupy separate namespaces.

`InMemoryWorkflowDefinitionRegistry` is a reference/test adapter only. It is process-local, loses data on restart and is not an implementation of the durable CONT-03 registry.

## 4. Durable port contracts

The new ports are:

- `WorkflowDefinitionRegistry`
- `WorkflowRepository`
- `WorkflowExecutionLeaseStore`
- `StepAttemptStore`
- `WorkflowCheckpointStore`
- `CompensationStore`
- `ApprovalStore`
- `TimerStore`
- `WorkflowEventStore`

The contracts impose the following adapter rules:

1. All reads and writes are qualified by platform/tenant scope.
2. Instance mutations use optimistic `InstanceVersion` compare-and-swap.
3. Database adapters use database time, not caller-supplied wall clocks, for lease and commit decisions.
4. Leases are renewed/released using exact lease UUID, worker identity and fencing generation; resource writes validate the fence in the resource transaction.
5. Step intent is recorded before dispatch. A repeated effect identity with a different request digest is an idempotency conflict.
6. Step completion atomically finalizes the attempt, advances the instance/checkpoint, appends event history and enqueues any wake-up.
7. Compensation intent is persisted before the external call; ambiguous outcomes remain pending for reconciliation.
8. Approval decisions record a non-nil authenticated principal, idempotency key and policy version; the authorization service must authorize before calling the store. Approval gates require 1–8 approvals, a bounded expiry, and dual-control policies require at least two distinct approvers.
9. Approval decision commit is an atomic decision/gate-resolution/instance-transition/event/wake-up transaction. The database enforces idempotency on `(scope, instance_id, gate_id, idempotency_id)`, counts distinct approvers against the persisted gate policy, verifies the policy version, and derives the resulting state from the persisted gate policy (the command's target state is validated but is not an authority override).
10. Timer rows are scheduled only through the same repository transaction that creates the instance or commits the state/step transition. The timer port only claims, renews, completes or cancels timers. Completing a claim atomically marks it fired, appends its timer event and enqueues its wake-up.
11. Compensation begins by atomically transitioning to `Compensating`, persisting the complete bounded compensation plan and appending the event/wake-up before any external compensation is dispatched. Plan entries must match scope, instance and run generation and have unique step IDs/effect IDs with contiguous reverse ordinals matching plan order. Each compensation outcome commit verifies the exact lease/fence and atomically appends its event/wake-up. Step outcome classes are constrained to compatible workflow next states (for example, a permanent failure cannot mark the workflow completed).
12. Event history is append-only with database-assigned monotonic per-instance sequence and bounded reads.
13. Every tenant scope rejects a nil tenant UUID at write boundaries. Commands also reject nil instance, attempt, lease, event, effect and approval idempotency identities where those identifiers are required.
14. `StepCompletionCommit` restricts outcome/state combinations: indeterminate outcomes quarantine; permanent failures cannot transition to success; retryable failures remain runnable/waiting; succeeded steps may advance or complete.
15. Compensation plan order is explicit and contiguous in reverse execution order. Timer claims must have an exact non-nil lease and a lease expiry later than the timer's due time.

## 5. Idempotency identity

`EffectId::derive` uses UUIDv5 over a domain-separated identity containing scope, instance UUID, logical run generation, stable step ID, forward/compensation kind and a caller-defined stable effect slot.

Attempt UUID and attempt number are intentionally excluded: retries of the same logical external operation must reuse the same idempotency identity. A reviewed new run generation, new effect slot, different tenant or different operation kind produces a different identity. Multi-effect handlers must provide a deterministic stable effect slot for every side effect.

`EffectRequestDigest::for_payload` recursively canonicalizes the normalized request JSON using the declared canonicalization v1 rule before hashing. Step intents require the digest to match the step input payload; compensation intents persist the request payload and require a matching digest. Durable adapters must enforce uniqueness on `(scope, effect_id)`: identical digest is an idempotent retry, different digest is a hard idempotency conflict. This gives receivers a stable deduplication key but does not by itself provide exactly-once external execution. A receiver must enforce idempotency and ambiguous outcomes still require reconciliation.

## 6. Explicit bounds

| Resource | Bound |
|---|---:|
| Workflow/step/handler identifier | 128 bytes |
| Steps per definition | 1,024 |
| Per-step dependency/fan-out | 256 |
| Parallel steps | 256 |
| Retry attempts (total) | 32 |
| Step timeout | 24 hours |
| Workflow maximum runtime | 30 days |
| Retry maximum delay | 7 days |
| Canonical manifest | 256 KiB |
| Workflow input/output payload | 1 MiB |
| Event payload | 64 KiB |
| Event/checkpoint page | 1,000 records |
| Lease TTL | 1 second–15 minutes |

Bounds are contract defaults. Deployments may choose stricter policy, but adapters must not silently raise these ceilings.

## 7. Tests added

Rust unit tests cover canonical identifiers, non-zero deserialization, retry/TTL/page bounds, payload bounds, deterministic/content-sensitive digest, stable retry identity, tenant/run scoping, result-certainty/state validation, nil tenant identity rejection, dual-control approval requirements, authenticated approval identity, approval decision/event atomicity, timer-claim correlation, compensation-plan uniqueness/order, compensation outcome/event correlation, incompatible step outcome/state rejection and strict operation request-digest validation. Registry tests cover idempotent re-registration, immutable version conflict, tenant/platform separation and exact digest lookup.

The tests are authored but were not executed in this environment because `cargo`, `rustc` and `rustfmt` are unavailable. The source-conformance guard and Python repository regressions are separately executable; they are not a substitute for native Rust tests.

## 8. Remaining work

- CONT-03: durable PostgreSQL/MySQL adapters, migrations, RLS, database-time claims and atomic persistence.
- CONT-04: dispatcher, handler registry and KF03/KF04/KF05 integration.
- CONT-05: durable compensation outcomes, authenticated approval service and timers.
- CONT-06: adversarial isolation, chaos, measured performance and operations qualification.

**CONT-02 is not production accepted.**
