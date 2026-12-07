# KF06 CONT-05-04-01 — Governed Operator Recovery Ledger

**Status:** source implementation candidate; durable execution is intentionally not implemented in this increment.

## 1. Boundary

This increment provides a durable governance record for a proposed operator recovery action. It does not release quarantine, replay a step, migrate a definition, mutate workflow state, call an external provider, or bypass the normal workflow execution path. A later executor must re-read the action and workflow under the canonical transaction/lock order, re-authorize the current policy, check the KF05 resource fence, and prove effect identity before performing any operation.

## 2. Supported operation intents

- `release_quarantine`: records an operator's declared external outcome for a quarantined attempt; the executor must reconcile the attempt/effect ledger before any state change.
- `replay_step`: requires either `deterministic_projection` (which must never invoke an external adapter) or `provider_idempotent` (which must reuse the original attempt/effect identity, request digest and provider idempotency key).
- `migrate_definition`: requires a same-scope, same-workflow, strictly forward definition reference and records migration handler, mapping digest and dry-run digest.

Source workflow states are intentionally narrow. Quarantine release requires `Quarantined`; replay requires `Failed` or `Quarantined`; definition migration requires `Quarantined` or `Suspended`.

## 3. Governance protocol

1. Caller identity and scope are obtained from `AuthenticatedWorkflowActor`; caller-supplied tenant/principal fields are not accepted as authority.
2. The injected authorizer evaluates the action using the active policy and returns a policy version plus required quorum. Quorum is constrained to 2–8 distinct approvers.
3. The service pins the policy version in the durable action. Retries re-authorize against the exact pinned policy before returning the existing action.
4. The request is bound to the workflow state, instance version and run generation observed by the request. The database adapter locks the workflow instance and checks those values again before insert.
5. The requester cannot approve their own action. Each principal receives at most one immutable vote for an action. A negative vote rejects the action; the positive quorum marks it `Approved`.
6. `SecurityIncidentContainment` is the only break-glass reason. It still requires the injected high-privilege authorizer, evidence reference, requester/approver separation and 2–8 distinct approvers, and its approval window is capped at five minutes. It does not bypass scope isolation or later KF05 fencing.
7. Decisions re-check policy version, action expiry and the exact workflow state/version/generation under the database lock. A changed workflow marks the request `Stale`.
8. The action expires using database time. Expiry is processed by a bounded sweeper; the decision path independently checks expiry so sweeper lag cannot extend authority.
9. Every state change appends a hash-chained audit record in the same SQL transaction as the action projection update.

## 4. Persistence and isolation

PostgreSQL and MySQL have separate adapter implementations and reversible migration pairs. The action projection stores scope, instance, idempotency identity, expected workflow version/generation, requester, policy version, quorum, expiry and current audit head. Approval and audit rows are append-only and use restrictive foreign keys so action history cannot be removed by deleting its parent.

PostgreSQL enables row-level security and requires transaction-local tenant context for tenant-scoped access. MySQL applies explicit `(scope_kind, tenant_scope_id, instance_id, action_id)` predicates and relational constraints; shared-credential MySQL does not provide PostgreSQL-equivalent hostile-tenant isolation. Deploy per-tenant principals or a separately verified database enforcement model when tenants are adversarial.

The per-action audit hash binds the previous hash, tenant/platform scope, workflow instance, action ID, sequence, event ID, event kind, actor, reason/evidence references, canonical JSON payload and database timestamp. Audit verification rejects gaps, reordering, altered payloads and chains mixing scopes, instances or action IDs.

## 5. Idempotency and conflict semantics

- Request idempotency is `(scope, instance_id, idempotency_id)` plus an immutable request digest and requester identity.
- Exact request retries return the prior record only after authorization against its pinned policy version.
- Approval idempotency is action/principal uniqueness plus an immutable approval ID and decision digest. Reusing an ID with changed content, or attempting a second distinct vote by the same principal, is a conflict.
- A decision cannot be accepted after expiry, after the action has resolved, or after workflow version/generation changes.
- Unknown/invalid operation kinds, invalid references, insufficient quorum, unsupported replay safety and stale state fail closed.

## 6. Required next increment

CONT-05-04-02 must implement the governed executor. It must not treat `Approved` as sufficient authorization by itself. It must bind a one-shot execution claim to the exact action ID, expected workflow state/version/generation, current policy, KF05 durable fence and replay-safe effect identity; then commit the recovery transition and an immutable execution audit event atomically. External effects remain indeterminate until reconciled; the executor must not claim exactly-once behavior.
