# KF04 Outbox and Inbox Operations Runbook

**Status:** operational draft; requires service-owner review and production-like rehearsal.

## 1. Before enabling a relay

- Verify all three schema migrations were applied and checksums match the migration ledger.
- Verify canonical writers have been deployed and the legacy relay has been disabled/drained.
- Verify a concrete `BrokerTransport` has been selected and provider-specific certainty tests passed. The current repository only defines a provider-neutral transport contract.
- Verify the relay uses a platform-authorized outbox store, bounded `max_in_flight`, a publisher deadline and lease heartbeat no greater than one third of the lease duration.
- Verify the reconciliation operator role and audit logging.

## 2. Event state handling

| State | Meaning | Operator action |
|---|---|---|
| `pending` | New durable intent | Relay may claim |
| `leased` | Worker owns a live fence | Do not manually mutate; wait or inspect worker |
| `published` | Broker acceptance was acknowledged and fenced | Terminal for relay |
| `retrying` | Provider proved non-acceptance; backoff scheduled | Relay may claim when due |
| `dead_letter` | Permanent failure proven or retry budget exhausted | Investigate and use governed repair policy |
| `indeterminate` | Acceptance may have occurred; blind retry unsafe | Reconcile from broker/receiver evidence; no normal delivery claim |

An expired `leased` record is moved to `indeterminate`. Do not change it directly to `pending` or `retrying` without evidence that the broker did not accept it or a receiver-side idempotency guarantee.

## 3. Indeterminate reconciliation

1. Identify the event by event UUID and inspect the stable idempotency key, topic and attempt history.
2. Claim the event with the dedicated reconciliation lease. Normal delivery workers must not claim it.
3. Query the selected broker or receiver ledger using the provider-supported idempotency/event identity.
4. If accepted is proven, resolve to `published`.
5. If non-acceptance is proven, resolve to `retrying` or `dead_letter` according to policy.
6. If evidence remains ambiguous, leave it `indeterminate`, release/expire only through the fenced reconciliation lifecycle and escalate to the event owner.
7. Record evidence, actor, timestamp and decision. Never include payload secrets in the incident log.

## 4. Inbox conflicts and duplicates

- Identical `(tenant_scope_id, consumer_id, event_id)` with identical payload digest and schema is a duplicate; completed response is returned and handler is skipped.
- Same key with different digest/schema is a conflict. Quarantine and investigate producer identity, event mutation or event-ID reuse. Do not overwrite the inbox row.
- A transaction callback failure should roll back inbox marker, domain mutation and outbox append. Confirm with database evidence before replaying.
- Never perform remote side effects inside the inbox transaction unless the remote receiver enforces the same idempotency token.

## 5. Incident triage

Capture database engine/version, migration checksum, event UUID, tenant scope (redacted/hashed per policy), consumer/worker ID, lease token fingerprint, event type/topic, attempt count, delivery state, error class, broker receipt ID and trace/correlation ID. Do not capture credentials or raw payloads.

Escalate if any of the following occur:

- Indeterminate age exceeds the approved SLO;
- heartbeat failures spike;
- stale-fence failures occur unexpectedly;
- dead-letter or retry backlog grows continuously;
- inbox digest conflicts spike;
- tenant scope mismatches occur;
- outbox-to-broker age exceeds the service objective.

## 6. Rollback / cutover

Stop writers first, drain active transactions, stop KF04 relay workers, preserve non-terminal rows and record broker/inbox state. Do not deploy the legacy relay while KF04 relay is still active. Because the canonical writer is not dual-writing the old outbox, state transfer or replay must be explicit and rehearsed; a simple binary rollback can lose or duplicate intent.

## 7. Data retention

No automatic inbox/outbox retention policy is implemented in this increment. Do not delete `published`, `dead_letter` or `processed` records until retention periods, audit obligations, replay horizon and backup/restore implications are signed off. Early inbox deletion can make old broker redelivery execute business effects again.
