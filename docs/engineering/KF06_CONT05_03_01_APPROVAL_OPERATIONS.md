# KF06 CONT-05-03-01 — Authenticated approval operations and expiry sweeps

**Status:** source implementation candidate; native/database qualification not run.

## Scope

This sub-increment adds an application service above the durable approval ledger already implemented in CONT-03. It does not introduce a second approval database or move quorum truth out of PostgreSQL/MySQL.

## Decision path

1. The host supplies an `AuthenticatedWorkflowActor` backed by its verified authentication context. Implementations must not deserialize principal or tenant scope from request JSON or untrusted headers.
2. The service reads the durable gate snapshot and its database-clock observation time.
3. The injected `WorkflowApprovalAuthorizer` evaluates the authenticated principal against the exact persisted policy version and returns a grant tagged with that same version.
4. The service reads the current workflow instance and requires `WaitingForApproval`.
5. It predicts the expected next state from the durable approval count. It composes a bounded optimistic commit, decision event and final wake-up.
6. The PostgreSQL/MySQL `ApprovalStore` transaction remains authoritative. It locks the instance then gate, rechecks policy version, gate expiry, resolved state, duplicate principal rules, quorum and instance version; records the decision; updates the instance/gate; appends the event; and inserts any wake-up through KF04 in the same transaction.
7. A version conflict causes a bounded re-read/retry. An exact prior idempotency record returns the prior decision only when all request identity fields and the authenticated principal match; it also re-reads the immutable gate, verifies the prior decision's stored policy/expiry against that gate, and re-runs the authorizer before returning workflow data.

## Dual-control and policy pinning

- The durable gate stores `policy_version`, `required_approvals`, `require_distinct_approvers` and `dual_control`.
- Dual control requires at least two approvals and distinct approvers at contract creation and is checked again by the persistence adapter.
- The authorizer's returned policy version must equal the stored gate version. A new policy rollout cannot silently reinterpret an already-open gate.
- The adapter checks the exact version again while holding the gate row lock; the service snapshot is an optimistic input, not the final authority.
- Distinct-principal enforcement remains a database transaction invariant, not an in-process set.

## Expiry sweeps

- `ApprovalOperationsStore::expire_due` accepts a validated bounded batch and scopes every query by platform/tenant authority.
- Candidate discovery uses the database clock. For each candidate, the transaction locks the workflow instance before the gate, matching the decision path's lock order.
- If the gate remains unresolved and expired, the sweep marks it resolved. A workflow still in `WaitingForApproval` transitions to `Failed` with an incremented instance version and an append-only `workflow.approval.expired` event in that same transaction.
- If the workflow has already moved to another state, only the stale unresolved gate is closed; no unrelated workflow transition is made.
- There is no caller-supplied clock, and the expiry index supports bounded scans over unresolved rows.

## Failure and replay behavior

- Authorization denial does not call the decision store.
- Policy-version mismatch fails closed.
- An expired or resolved gate cannot accept a new decision; the store rechecks this under lock.
- Repeating an identical decision ID and payload is idempotent only after re-authorization against the gate's pinned policy. Revoked actors do not receive the previous approval record or workflow input/output on retry.
- Reusing an idempotency identity with a changed principal, vote or evidence reference is an idempotency conflict.
- Snapshot validation rejects a persisted approved-vote count above the configured quorum; the adapter still re-derives the authoritative count under lock.
- Quorum completion and rejection both emit a durable wake-up; partial approval does not wake the workflow.
- Expiry sweep and decision race through the same instance -> gate lock order. Only one transaction may resolve the gate.

## Explicit limits

- The host authentication adapter and concrete policy authorizer are integration points; this source increment defines the capability boundary but does not provision identity or policy infrastructure.
- Native Rust formatting/compilation/Clippy/Tokio tests and live PostgreSQL/MySQL race/RLS tests have not been executed in this environment.
- Event waits, timer dispatch, suspension/resume preservation and workflow deadline sweeps are CONT-05-03-02, not claimed complete here.
- KF06 remains unaccepted until the entire phase's security, native build, live database, chaos, performance and operations gates pass.
