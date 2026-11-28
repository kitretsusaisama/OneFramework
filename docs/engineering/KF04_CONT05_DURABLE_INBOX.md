# KF04 CONT-05 — Durable inbox atomicity and tenant isolation

**Status:** PostgreSQL/MySQL source adapters and migrations present; live database and operational-policy acceptance open.

## Data contract

The durable inbox key is `(tenant_scope_id, consumer_id, event_id)`. A row stores schema identity, a 32-byte payload digest, processing status, timestamps and an optional cached response. The same event ID with a changed payload digest or schema ID is a conflict, not a duplicate.

Platform scope uses the reserved nil tenant-scope UUID. Tenant scopes use the tenant UUID. PostgreSQL enables RLS and uses transaction-local tenant context; MySQL applies explicit adapter scope and composite tenant-key predicates because it has no RLS.

## Atomic processing API

`PgInboxStorage::execute_once` and `MySqlInboxStorage::execute_once` execute the inbox insert, caller callback, domain mutation, any same-connection outbox append, inbox finalization and commit in one SQL transaction.

- New event: callback runs once; status finalizes to `processed`; transaction commits.
- Identical processed event: callback is skipped and cached response returned.
- Same event ID with different bytes/schema: `ConflictingDuplicate` is returned.
- Handler or finalization failure: transaction rollback is explicit; no processed marker or outbox/domain effects should remain.
- Success requires exactly one row to be finalized.

The callback must not perform an external side effect. It should write local domain state and append further outbox intent through the same transaction. External side effects happen later through another outbox relay and require a receiver idempotency protocol.

## Runtime tests required

- concurrent duplicate delivery from distinct connections;
- process termination before commit;
- handler failure after domain/outbox writes;
- payload/schema conflict;
- PostgreSQL RLS roles and GUC unset/mismatch;
- MySQL tenant scope crossing and pooled connection reuse;
- inbox duplicate response retrieval and outbox atomicity.

The repository contains environment-gated tests for duplicate, conflict, rollback and outbox append. They have not been executed without live DB endpoints.

## Open operational decisions

Retention/compaction, poison-message policy, conflict quarantine, governed replay, and operator repair controls are not yet implemented. Do not delete inbox rows until the maximum broker redelivery/replay horizon and business idempotency horizon are explicitly decided; deleting too early reopens duplicate effects.
