# KF06 governed recovery execution runbook

## Operating rules

- Never execute a recovery action directly from its `Approved` ledger state. Use the governed execution service.
- Worker scope, principal and worker ID must come from the host's verified workload identity.
- The execution authorizer must validate the worker/principal relationship against the exact policy version pinned to the action.
- Never accept a caller-provided fence epoch or reuse a workflow-instance generation as a cross-workflow resource token.
- A `Claimed` lease is valid only for its exact execution ID, claim token, worker, attempt and KF05 epoch.
- The host must persist and reuse the same `execution_id` when retrying an ambiguous claim request. Never manufacture a new request ID just because the response timed out; use a new ID only for a new authorized attempt after a proven-not-accepted result.
- Keep the per-attempt ledger and latest-action projection together. Do not delete or manually rewrite historical attempt identities.
- Every terminal execution outcome must carry an opaque governed evidence reference. Worker outcomes require a governed evidence-store reference; system expiry records point to their exact immutable audit event using `evidence://kelson/recovery-audit/{event_id}`.
- Only `RetryableNotAccepted` is eligible for another automatic claim; at most five attempts.
- `Indeterminate` and expired claims require operation-specific reconciliation. Do not reset them to retryable manually.
- Do not invoke external handlers or make network calls inside the DB transaction that validates the resource fence.

## Expired claims

Run the supervised host expiry loop using a small bounded batch and database-clock semantics. Alert on sweep lag, repeated adapter failures and any non-empty indeterminate backlog. Expiry is not success and is not proof that an external side effect was not accepted. Its outcome-evidence URI resolves to the hash-chained audit entry documenting the database-observed expiry; it is not provider confirmation.

## Incident response

If a claim expires or returns `LeaseLost`, stop the worker. Do not reacquire the same action. Inspect the immutable action/approval audit, execution projection, provider idempotency record and authoritative domain state. The later CONT-05-04-02-02 handler/reconciler must establish whether the effect succeeded, was definitely not accepted, or remains unknown.

## Platform limitations

PostgreSQL uses RLS plus tenant-local context. MySQL relies on fixed scope predicates and privileges; a shared credential alone is not a hostile-tenant isolation boundary. The sweeper and worker APIs are not host-wired by this increment. Native Rust and live database qualification are still release gates.
