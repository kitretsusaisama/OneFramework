# KF06 Operator Recovery — Governance Runbook

## Safety rule

An approved recovery action is an authorization record, not an executed repair. This increment has no endpoint or worker that applies it. Do not manually update workflow rows or invoke adapters based only on `status='approved'`.

## Request lifecycle

1. Open a recovery request under an authenticated operator identity and the intended workflow scope.
2. Select one reason code and attach a governed `evidence://namespace/artifact` reference. Evidence content must remain in the separately authorized evidence service.
3. Use the narrowest operation. For replay, prefer deterministic internal projection. External replay requires the original effect ID, request digest and provider idempotency key.
4. The system pins the authorizer's policy version and quorum. Quorum is 2–8 approvers; the requester is excluded. `SecurityIncidentContainment` is the sole break-glass reason and caps the approval window at five minutes; it still requires a high-privilege policy grant and the full independent quorum.
5. Approvers must be distinct principals and must be authorized against the pinned policy version. Every vote is immutable.
6. A negative vote rejects the action. Workflow state/version/generation drift marks the action stale. Expiry is checked using database time.
7. Retrieve the complete audit chain from sequence 1 and run the audit verifier before using the record as evidence.

## Audit verification

- Fetch pages in ascending sequence order. Reassemble a complete chain beginning with sequence 1 before calling `verify_recovery_audit_chain`.
- Reject a chain with a missing sequence, non-matching previous hash, malformed digest, mixed tenant/platform scope, mixed workflow instance, mixed action ID, or altered payload.
- Preserve the action record, all approval records, audit events, migration version and the external evidence reference in the incident case.

## Database isolation

- PostgreSQL: use the approved tenant role and transaction-local `kelson.tenant_id`; platform operations use the dedicated platform role.
- MySQL: every query is scope-qualified. A shared database credential is not an RLS boundary. Do not use this adapter for hostile multi-tenant isolation without separate credentials/principals or a verified enforcement layer.
- Do not disable append-only triggers or foreign-key restrictions to repair a recovery record. Treat audit integrity failure as a security incident.

## If a request is stuck

- `awaiting_approval`: verify pinned policy availability, eligible approver membership and action expiry.
- `stale`: create a new request against the current workflow version/generation only after re-reading all workflow and effect records; never edit the prior request.
- `expired`: submit a new request with current evidence and a new idempotency identity if the policy permits.
- `rejected`: do not retry by changing the decision record. Escalate through the normal incident/policy process.
- `approved`: wait for the separately released fenced executor increment. Do not perform manual repair.

## Not yet operationally qualified

Native Rust build/Clippy/tests, clean-install/upgrade/rollback against PostgreSQL and MySQL, multi-process concurrency tests, failover tests, metrics/alerts, host integration and performance SLOs remain open. Production acceptance is blocked.
