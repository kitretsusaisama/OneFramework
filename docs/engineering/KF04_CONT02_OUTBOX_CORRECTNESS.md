# KF-04 CONT-02 / CONT-02B — Outbox correctness hardening

**State:** Source implementation increments CONT-02 and CONT-02B; not runtime accepted.  
**Baseline:** `eghil-platform-kf03-cont03-05.zip` repository state.  
**Scope:** in-memory `OutboxStorage` implementations, relay worker state transitions, reconciliation API, and in-process domain/outbox sample.

## Problems addressed

The prior source had several independent correctness defects:

1. The platform-services in-memory store allowed a matching owner/token to finalize after lease expiry unless another worker had already reclaimed the row.
2. The adapter store applied lease expiry checks inconsistently: published had a check, while retry and dead-letter were owner/token-only.
3. Lease boundary semantics used `< now` in some paths. This treated a lease as live at the exact expiry instant.
4. `mark_indeterminate_fenced` and `reconcile_indeterminate_fenced` defaulted to `Ok(())` while performing no mutation.
5. `AtomicDomainContext` inserted records sequentially; if a later record was duplicate, earlier records remained even though domain state did not commit.
6. Adapter maps could overwrite an existing record UUID after adding a new idempotency key.
7. HashMap iteration determined claim batch order; aggregate ordering was not actually enforced.
8. The reconciler depended directly on `InMemoryOutboxStore`.
9. The relay worker treated unknown publish outcomes as retryable, risking duplicate side effects.
10. Relay worker persistence errors for retry/dead-letter/ack were discarded.
11. Enqueue APIs accepted caller-preseeded dispatch state, allowing a new record to arrive already Leased or Published.
12. Aggregate sequence positions were not unique at enqueue time, so two events could claim the same stream position.
13. Publish certainty was inferred from message text, allowing wording changes to change delivery safety decisions.

## Implemented source changes

### Lease and claim invariants

- Platform and adapter in-memory stores use an exclusive expiry boundary: a lease is invalid when `lease_expires_at_epoch_ms <= now_epoch_ms`.
- Published, retry, dead-letter and indeterminate transitions validate the expected status, worker owner, token and live expiry.
- Dead-letter transitions now accept an explicit `now_epoch_ms` in the test/in-memory contract.
- Expired delivery leases become `Retrying`, have their ownership fields cleared and become immediately eligible according to the supplied test clock.
- Claim batch selection is sorted deterministically by creation time, aggregate identity, event sequence and event ID.
- A later extant aggregate sequence is blocked while an earlier sequence is anything other than `Published`. A dead-letter or indeterminate predecessor therefore requires an explicit operator/reconciliation decision before the stream can advance.
- Expired `Indeterminate` rows are claimed through a separate reconciliation lease operation. They remain `Indeterminate` and cannot be picked up by ordinary delivery workers. Reconciliation claiming does not increment delivery attempt count.

### Storage port and atomic batch

- Added `enqueue_batch_atomic`; its default returns `UnsupportedOperation`, never success without writes.
- Added `get_record` and `claim_indeterminate_batch` fail-closed defaults.
- Made `mark_indeterminate_fenced` and `reconcile_indeterminate_fenced` mandatory trait methods, forcing each storage implementation to define their behavior.
- Platform and adapter in-memory implementations prevalidate all idempotency keys and record IDs before batch insertion.
- New records must have non-empty idempotency/event identity, complete aggregate metadata, and clean store-owned Pending state; callers cannot preseed attempt, lease or publication fields.
- Both stores reject duplicate `(tenant, aggregate_type, aggregate_id, event_sequence)` positions, including duplicates within one atomic batch.
- `AtomicDomainContext` now calls the atomic batch port and uses a trait object rather than hard-coding the platform in-memory implementation.
- The context documentation now explicitly limits it to in-process state. It is not a crash-atomic durable Unit of Work.
- `IndeterminateReconciler` now depends on `OutboxStorage` and can claim expired indeterminate records for a reconciliation worker.

### Relay outcome handling

- Added typed `PublishFailureKind`: `RetryableNotAccepted`, `PermanentNotAccepted`, `RateLimited { retry_after_ms }`, and `UnknownOutcome`.
- Added `EventPublisher::publish_with_outcome`; its backward-compatible default maps every failure to `UnknownOutcome`, because legacy publishers cannot prove non-acceptance.
- The relay worker now makes retry, dead-letter and indeterminate decisions from typed outcome, not error-message keywords. A supplied rate-limit delay is honored.
- `FailureKind::UnknownOutcome` remains non-retryable in the legacy retry helper.
- Retry/dead-letter/indeterminate and published-ack persistence failures are surfaced instead of silently ignored.

## Required follow-on work

### Durable storage is not yet wired

The repository contains `PgOutboxStore` and `MySqlOutboxStore` for a separate legacy `eghil_event::OutboxStore` interface. Those implementations do not establish this `platform_services::events::OutboxStorage` lease-fencing, atomic-batch or indeterminate-reconciliation contract. KF-04 CONT-03 must implement the new port explicitly and avoid conflating the two abstractions.

### Important remaining gaps

- `recover_expired_leases` still returns a bare count rather than `Result`; a durable adapter cannot report storage failure through this contract yet.
- The worker still supplies one `now_epoch_ms` value across a potentially long `pump_once`. Durable adapters must use DB time; the API should be refined to avoid worker-time authority.
- Typed publisher certainty is present at the platform contract, but real broker adapters must explicitly implement it and prove the classification for their transport/client. The conservative default parks errors as `UnknownOutcome`; this is safe but can reduce availability until a concrete adapter reports trusted non-acceptance.
- This relay worker does not yet heartbeat/renew an outbox lease during a long publish. A publish may outlive the lease; stale acknowledgement is fenced, but duplicate external publication remains possible unless the broker honors the stable event idempotency key.
- The in-memory `AtomicDomainContext` does not make persistent aggregate writes and outbox insertion crash-atomic. Production requires the aggregate write and outbox rows to share one database transaction.
- Consumer inbox deduplication is not proven atomic with consumer side effects. A durable inbox and the business mutation need one transaction or a receiver-side idempotency protocol.
- Durable database constraints for aggregate sequence uniqueness, dead-letter stream-unblock policy, and outbox idempotency retention still require explicit schema and operational decisions.

## Verification

- Python contract suite: **75/75 passed**.
- KF-04 source guard: **35/35 passed**.
- Rust regression tests added for enqueue validation and typed publisher certainty; they are not executed in this environment.
- Rust compilation/tests/Clippy/rustfmt: **not run** (`cargo`, `rustc` and `rustfmt` are not installed in the execution environment).
- PostgreSQL/MySQL integration: **not run**; no live database evidence.

The source guard checks source shape, not Rust semantics. It does not close any durable adapter or runtime acceptance gate.
