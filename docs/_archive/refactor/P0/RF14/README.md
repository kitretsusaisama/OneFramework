# RF14 — Persistence, Transactions and Event Delivery

**Status:** storage contracts, adapter code and migrations are present; live dual-database qualification is not run.

## Existing source evidence

- `platform/keel-events/src/domain.rs` defines `OutboxEvent`, listener dispatch and an `OutboxStore` port.
- `OutboxPump` uses at-least-once dispatch and marks rows published only after listener success; failed dispatch remains eligible for redelivery.
- Outbox idempotency keys are content/tenant-sensitive and regression tests exist in `platform/keel-events/src/lib.rs`.
- `crates/adapters/src/database/outbox_scope.rs` makes tenant/platform outbox scope explicit. The MySQL path performs explicit filtering because MySQL has no PostgreSQL-style RLS; PostgreSQL gets the same filter as defence in depth.
- `database/migrations/` includes durable outbox/inbox, ordered inbox, idempotency, fencing, scheduler and KF23 key-agent migrations.
- Adapters are feature-separated for PostgreSQL and MySQL.

## Unproven integration

The existence of an outbox port and SQL schema does not prove the domain mutation and outbox append share the same SQL transaction. An in-memory outbox is suitable for tests/degraded boot but does not provide durability. Migration files in the main database directory do not establish a complete paired MySQL migration set or runtime schema parity. Rust source tests do not prove crash recovery against real DBs.

## Required integration

- Every domain mutation plus outbox insert commits or rolls back atomically.
- Inbox deduplication and aggregate sequence checks share the handler transaction.
- Publisher leases are durable/fenced; retry and poison-event behavior is bounded and observable.
- PostgreSQL RLS roles, grants, tenant context and MySQL explicit tenant filter/privilege model are tested under least privilege.
- Migration runner verifies version, checksum, lock/fencing, transactional behavior, upgrade/downgrade safety and backup/restore paths.
- Run identical behavioral conformance scenarios against PostgreSQL 16 and supported MySQL 8 version.

## Acceptance

Live DB tests prove rollback atomicity, same-key/different-payload refusal, cross-tenant isolation, ordered aggregate processing, publisher crash/restart, concurrent claim exclusion, lease expiration and idempotent replay. No “exactly once” claim: external delivery remains at-least-once unless the external receiver participates in an idempotency protocol.
