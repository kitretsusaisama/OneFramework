# KF06 Approval Operations Runbook

## Readiness prerequisites

1. Bind `AuthenticatedWorkflowActor` only to the verified host authentication/session context.
2. Configure a production `WorkflowApprovalAuthorizer` that evaluates current grants against the gate's exact persisted policy version.
3. Ensure decision APIs derive tenant/platform scope from the authenticated context; reject a caller-provided scope or principal.
4. Configure a bounded approval expiry sweep for each authorized platform/tenant scope. Do not run unscoped cross-tenant sweeps.
5. Apply migration `20261121000008_kf06_approval_expiry_index` on PostgreSQL/MySQL before enabling high-cardinality approval workloads.

## Operating rules

- A gate's policy version is immutable after creation. Policy rollout affects new gates; it does not rewrite pending approvals.
- Database time is authoritative for gate expiry. Do not use application-node wall clocks.
- Dual control requires at least two approvals and distinct approvers. The database enforces the persisted rule while holding the gate lock.
- Every final approval or rejection produces a KF04 wake-up in the same transaction as its decision event and instance transition. Partial approvals do not wake the workflow.
- Idempotent retries are authenticated reads: the service must re-check the actor against the pinned policy before returning a prior decision or workflow record. A matching idempotency key is not an authorization credential.
- Expiry sweeps lock workflow instance before gate. Keep this lock order consistent in any future approval mutation.
- Do not repair approval rows by direct SQL. Use the future governed operator recovery increment for manual repair.

## Incident handling

- `PolicyVersionMismatch`: stop decision submission, inspect the pinned gate version and current policy authorizer version; do not rewrite the gate.
- `GateExpired`: allow the expiry sweeper to close the gate, or investigate sweep lag. Do not extend `expires_at` directly.
- `IdempotencyConflict`: treat the request identity as reused with different decision content or principal; preserve the original audit record.
- `VersionConflict`: the service performs bounded re-reads; repeated conflict is an operational contention signal, not permission to bypass the store.
- Failed expiry event delivery is handled through the existing durable workflow event/outbox observation model; do not manually reinsert a second decision.

## Current limitations

The host authentication/policy adapter must be wired and tested before readiness. Native Rust, live DB, concurrency, RLS and tenant-isolation qualification are still open. Timer/event-wait operations are not part of this runbook's accepted capability set yet.
