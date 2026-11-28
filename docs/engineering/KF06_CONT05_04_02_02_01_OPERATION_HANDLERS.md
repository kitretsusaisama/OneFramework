# KF06 CONT-05-04-02-02-01 — Operation-specific recovery-handler contracts

**Status:** source candidate / preflight executor contract only
**Release state:** `NOT_ACCEPTED_BLOCKED`
**Baseline:** CONT-05-04-02-01
**Scope:** immutable operation handler bindings, exact source reads, typed prepared mutations, evidence/digest validation, resource-specific KF05 fence identities and the atomic commit port.

## 1. Scope boundary and superseding implementation

The original CONT-05-04-02-02-01 increment supplied the source-preflight contracts described in this document. The KF13.01 follow-on now adds PostgreSQL and MySQL `WorkflowRecoveryOperationCommitStore` implementations, idempotent commit receipts, shared command-digest/mutation preparation, and host registration of the governance, execution, source and commit storage ports. The source-preflight contract remains applicable; the original statement that both commit adapters are absent is historical and superseded.

The follow-on is still an implementation candidate, not an accepted production recovery path. Native Rust compilation, live database transaction/race qualification, production authorizer/provider/evidence-verifier bindings, and supervised operation heartbeat/cancellation remain unproven or unwired.

## 2. Authority layers

1. The dual-control action ledger proves who requested and approved the immutable recovery intent.
2. `WorkflowRecoveryExecutionService::authorize_existing` reauthorizes the already-claimed worker under the action's pinned policy version.
3. `WorkflowRecoveryOperationExecutor` reloads the workflow instance and exact source event/attempt; it prepares a typed mutation outside SQL transactions.
4. The PostgreSQL/MySQL commit store now rechecks approval, execution lease and KF05 fencing, then applies the domain mutation, event, KF04 outbox intent, audit and execution settlement in one SQL transaction; live driver qualification remains outstanding.

An `Approved` action is not execution authority. A claim lease is not a business-resource fence. The executor projection's KF05 token must not be reused as the resource-specific token for a shared business resource.

## 3. Handler binding

Projection handlers bind to `(exact DefinitionReference { scope, workflow_id, version, digest }, HandlerKey)`. Migration handlers bind to exact `(from DefinitionReference, to DefinitionReference, HandlerKey)` and only permit a forward version within the same scope and workflow. Registry insertion never replaces a binding.

The registry is process-local. Host startup must fail readiness when an approved action requires a handler binding that is absent. A process-local registry is not a distributed or durable code-distribution mechanism.

## 4. Source records and operation rules

The `WorkflowRecoverySourceStore` exposes exact scope + instance + record-ID reads. PostgreSQL and MySQL source adapters validate the decoded record against those same identities before returning it. PostgreSQL sets the transaction-local tenant context for RLS; MySQL authorizes the typed scope through its adapter scope guard and applies fixed scope predicates to each query. These read transactions are read-only preflight snapshots; the final commit must re-read/lock all mutable rows.

- **Quarantine release:** the target attempt must be `Indeterminate`; attempt ID, effect ID and request digest must match the approved action; the verifier returns an opaque evidence reference and authoritative outcome. Permanent abandonment targets `Failed`; confirmed success or confirmed non-acceptance targets `Resuming` for the commit adapter to complete correctly. `Quarantined` is terminal in the generic state machine, so only the governed, evidence-backed SQL commit path may apply this explicit override; do not relax the generic transition matrix.
- **Deterministic projection replay:** only the recorded source event and exact immutable definition/handler binding are used. The handler API does not pass an external-effect gateway or SQL transaction; because a registered closure could capture global clients, deployment review must enforce purity and prohibit network side effects. Its output is payload-bounded and digest-checked.
- **Provider idempotent replay:** the gateway receives the original attempt, effect ID, request digest and exact provider idempotency key. Lost acknowledgement/timeout must return `Indeterminate`, not success or safe retry. Only positively proven non-acceptance may return `RetryableNotAccepted`.
- **Definition migration:** from/to references are immutable and forward-only. The handler returns canonical mapping and dry-run proof payloads; their recomputed digests must match the digests approved in the action. The dry-run proof must also contain `input_digest` and `output_digest` equal to recomputed digests of the exact returned migrated input and output; a self-consistent report detached from those values is rejected. The target manifest is recomputed against its exact immutable `DefinitionReference`.

## 5. Resource fence identities

Prepared mutations derive stable resource subjects separate from the execution claim fence:

- `operator-recovery/resource/quarantine/{instance}/{attempt}`
- `operator-recovery/resource/replay/{instance}/{step}`
- `operator-recovery/resource/definition/{instance}`

These identities currently name workflow-runtime recovery targets (attempt, step projection or the instance's definition slot); they are not automatically the IDs of arbitrary business entities. An operation that changes a shared business entity must additionally obtain the canonical entity resource ID from its domain adapter and use a separate resource-scoped KF05 lock identity for that entity.

The SQL commit adapters combine each recovery resource ID with a typed `CoordinationScope`, allocate/use durable KF05 resource authority and call `check_and_advance_resource_fence` in the same transaction as the protected workflow mutation. Do not use a Redis-local generation or the per-action execution fence as the resource fence. This covers the workflow recovery resource subjects represented by the prepared mutation; arbitrary domain business entities still require their own canonical resource identity and domain adapter. The provider gateway contract in this increment carries idempotency identity, not a provider fencing token; no external provider fencing claim is made.

## 6. Atomic commit implementation (KF13.01 follow-on)

`WorkflowRecoveryOperationCommitStore::commit` is the sole persistence boundary for successful prepared mutations. Both SQL drivers now implement one transaction and the lock order: instance → action → current execution → execution KF05 authority → resource-specific KF05 authority → domain attempt/projection. They recheck quorum, expiry, expected state/version/run-generation, exact worker/execution/claim token, live execution fence and resource fence; then persist the workflow projection and affected attempt/checkpoint, append the workflow event, insert the KF04 outbox intent, append the hash-chained recovery audit, terminalize current execution plus attempt history, release both fence authorities, and persist an idempotent commit receipt.

A command digest protects duplicate/uncertain commit reconciliation. `get_receipt` and `WorkflowRecoveryOperationExecutor::reconcile_commit_receipt` allow the authenticated worker that owned a completed execution to read back the receipt without replaying a provider or recovery handler. A conflicting digest or mismatched actor/scope/execution is rejected. Source review does not prove SQL atomicity under driver concurrency; live PostgreSQL/MySQL verification remains required.

Every row commits or none do. No handler, verifier, provider gateway or network call may run while this transaction is open. The commit must be idempotent under duplicate requests and must reject a conflicting operation/event/outbox identity.

## 7. Heartbeat and cancellation

The executor does not own a background heartbeat task. The host must supervise `WorkflowRecoveryExecutionService::heartbeat` while a handler or provider call is active, stop dispatch immediately on renewal loss, and cancel the handler cooperatively. Provider adapters must not detach an unbounded request after the caller is cancelled. A cancelled or lost-lease provider call whose acceptance cannot be proven is indeterminate and must retain the original effect identity for reconciliation.

## 8. Explicit non-claims and remaining gates

- The commit adapter implementation is source-present but not native-compiled or live PostgreSQL/MySQL-qualified.
- No exactly-once guarantee is made for arbitrary external side effects; provider replay remains idempotency-key and outcome-certainty based.
- No production provider, evidence verifier, recovery-policy authorizer or identity provider is wired by the worker host. The worker host exposes the four storage ports to application modules.
- A host-supervised heartbeat/cancellation loop for an active recovery executor is not yet wired.
- Tenant/platform adversarial tests, multi-process races, process-kill, DB failover, performance and release-owner acceptance remain open.
