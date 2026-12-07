# KF04 CONT-03B — Canonical execution-pipeline wiring and cutover

**Status:** source-level canonical wiring implemented; deployment cutover not yet qualified.

## Canonical write path

`PostgresBackend` and `MySqlBackend` now append queued `OutboxMessage` values to `platform_outbox` inside the same SQL transaction that writes domain state, deltas and audit records. The legacy `outbox` table is not dual-written. Dual-writing would create two relay sources and can produce duplicate external delivery.

The persisted `topic` retains `OutboxMessage.topic`; `event_type` is not substituted for broker routing. Migration `20261121000003_kf04_outbox_topic` adds the column and backfills existing outbox records from `event_type` as a compatibility default.

## Tenant authority

The canonical backend passes the tenant identifier derived from its authenticated execution context to `enqueue_batch_in_transaction_scoped`.

- PostgreSQL validates the supplied record scope and checks that the caller-owned transaction already has the matching transaction-local `kelson.tenant_id`. It does not create tenant authority after earlier domain writes.
- MySQL has no native row-level security. The scoped helper verifies that each record is within the explicitly supplied tenant scope. Production must additionally use least-privilege credentials and keep the authenticated execution context as the only source of this scope.
- A platform-owned transaction uses `None` tenant scope and platform records. A platform-capable adapter cannot append tenant-owned records through the unscoped caller-transaction helper.

## Cutover invariants

1. Apply and verify outbox, inbox and topic migrations before deploying writers.
2. Drain all old application instances that still write to the legacy `outbox` table.
3. Disable and drain the legacy event relay before enabling the KF04 `platform_outbox` relay.
4. Deploy the canonical writer and the selected concrete broker transport as a coordinated release.
5. Verify that one logical event creates one outbox intent and that the route/topic is preserved.
6. Enable the KF04 relay only after provider certainty mapping and Indeterminate reconciliation are operational.
7. Monitor queue age, pending/leased/indeterminate/dead-letter counts and duplicate/idempotency conflicts through the canary.

## Rollback

Do not simply roll back the writer while KF04 relay workers remain active. First stop new writers, drain or park active leases, stop KF04 relay workers, record all non-terminal outbox state, then deploy a compatible prior writer/relay topology. Because the new and old tables are not dual-written, a rollback requires an explicit event-state reconciliation/transfer plan; it is not a transparent binary rollback.

## Exit criteria

- The live domain transaction test proves domain mutation and outbox append commit or roll back together on both engines.
- The event's exact topic and idempotency identity survive persistence and reload.
- Tenant mismatch attempts fail in both engines.
- A release rehearsal proves the legacy relay is disabled before the KF04 relay starts and that rollback does not drop or double-dispatch events.
