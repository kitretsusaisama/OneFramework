# KF-04 CONT-03 — Durable PostgreSQL/MySQL OutboxStorage

**State:** Source implementation increment created; not compiled, migrated or runtime accepted.  
**Scope:** `platform_services::events::OutboxStorage` implementations for PostgreSQL and MySQL, new schema, database-clock fencing, and caller-owned transaction append methods.  
**Compatibility:** The historical `outbox` table and `keel_event::OutboxStore` adapters are deliberately unchanged.

## Design decisions

### Separate schema and port

The new contract persists to `platform_outbox`. It does not adapt or reuse the legacy `outbox` table. The old store has a boolean `published` contract and cannot represent lease ownership, lease tokens, exclusive expiry, retry time, dead-letter state, indeterminate delivery, aggregate sequence, or the new idempotency uniqueness rule.

The PostgreSQL and MySQL forward migrations are:

- `database/migrations/20261121000001_kf04_durable_outbox.sql`
- `database/migrations-mysql/20261121000001_kf04_durable_outbox.sql`

The PostgreSQL reversible pair is under `database/migrations-pairs/`.

### Durable row invariants

`platform_outbox` persists event identity, tenant scope, idempotency key, event/aggregate identity, payload, delivery status, attempt count, current lease owner/token/expiry, availability, creation time, publication time and the last indeterminate reason.

The database enforces:

- Primary-key uniqueness for event IDs.
- Unique `(tenant_scope_id, idempotency_key)`. Platform rows share the reserved nil-UUID namespace; each tenant has an independent idempotency namespace. This avoids cross-tenant key collisions and prevents duplicate responses from becoming a cross-tenant key-existence oracle.
- Unique `(tenant_scope_id, aggregate_type, aggregate_id, event_sequence)` for aggregate events.
- Complete-or-empty aggregate identity.
- Valid delivery states and lease-field shape.
- Published timestamp consistency.
- Non-negative attempt counts and aggregate versions/sequences.

A nil UUID is reserved as `tenant_scope_id` for platform-level rows. Tenant IDs equal to the nil UUID are rejected by the Rust scope parser.

### Claim and fencing behavior

PostgreSQL claims use one `WITH ... FOR UPDATE SKIP LOCKED ... UPDATE ... RETURNING` statement. MySQL claims lock a deterministic candidate set in a transaction using `FOR UPDATE SKIP LOCKED`, then update/read each locked row before commit. Each claimed event gets a fresh lease token, owner, database-clock expiry and incremented delivery attempt.

Both adapters preserve stream ordering: an extant lower sequence in the same tenant/aggregate blocks a candidate unless that predecessor is Published. Dead-letter and Indeterminate predecessors therefore continue to block the stream.

Every fenced terminal/retry/indeterminate transition first locks the event row and then performs a conditional update that checks status, owner, token and strict expiry against the database clock. The separate post-lock update matters on MySQL because `UTC_TIMESTAMP()` is statement-stable; the expiry check must not use a timestamp captured before a lock wait.

The durable adapters ignore the port's `now_epoch_ms` arguments. Those inputs exist for deterministic in-memory tests only. PostgreSQL uses `clock_timestamp()`; MySQL uses `UTC_TIMESTAMP(6)` with a timezone-independent `TIMESTAMPDIFF` epoch conversion.

### Transactional domain append

`PgOutboxStorage::enqueue_batch_in_transaction` and `MySqlOutboxStorage::enqueue_batch_in_transaction` accept the caller's existing SQLx transaction. Each helper wraps its batch in a generated savepoint, so a failed append rolls back its own prefix even if the caller catches the error and later commits the outer transaction. A domain repository must perform its aggregate mutation and call the append helper on that same transaction, then commit once. `enqueue_batch_atomic` separately provides an all-or-nothing outbox-only batch transaction.

This increment provides the required transaction seam, but does **not** yet replace the legacy outbox writes in the existing `PostgresBackend` / `MySqlBackend` execution pipelines. Those pipelines still use the historical `OutboxMessage` shape and require an explicit routing/topic compatibility design before migration. Therefore production domain/outbox wiring is not claimed complete.

### Authorization

- PostgreSQL applies an explicit adapter tenant predicate and database RLS (`eghil_platform` for cross-tenant relay work; tenant roles are anchored to `kelson_current_tenant()`). Adapter-owned transactions set `kelson.tenant_id` transaction-locally and reject a conflicting context; no session-level GUC is left behind. Caller-owned domain transactions must already carry the matching tenant GUC before the domain mutation: the append helper rejects an unset or conflicting context and never retrofits authority after earlier statements. RLS is the final barrier, not a replacement for adapter scoping.
- MySQL has no native RLS. Every adapter must be constructed with `OutboxAccessScope::Platform` or `OutboxAccessScope::Tenant(tenant_uuid)`. Cross-tenant relay workers must use a dedicated platform-authorized pool. Tenant-scope construction rejects nil UUID and every query includes a scope predicate.

Do not share a platform-scoped MySQL adapter with tenant request paths. The Rust scope is a guardrail, not a substitute for distinct DB credentials and service composition.

## Source implementation inventory

- Added `PgOutboxStorage` implementing every `OutboxStorage` method.
- Added `MySqlOutboxStorage` implementing every `OutboxStorage` method.
- Added explicit `OutboxAccessScope` and nil-tenant rejection.
- Added same-transaction, savepoint-protected batch append helpers to both adapters; a failed append cannot leave a prefix in a caller-committed outer transaction.
- Added DB constraints/indexes for tenant-scoped idempotency, stream sequence, due claims, expired leases and tenant-created inspection.
- Aligned both in-memory storage implementations and the SQL adapters on tenant-scoped idempotency keys.
- Changed `recover_expired_leases` to return `Result<usize, OutboxStorageError>`; the relay worker now fails the pump when recovery persistence fails.
- Required pre-established tenant context on caller-owned PostgreSQL domain transactions; adapter-owned transactions may initialize their own transaction-local context.
- Added opt-in live DB test sources under `crates/adapters/tests/kf04_durable_outbox_tests.rs`.

## Validation status

| Check | Status |
|---|---|
| Source contract / implementation added | PASS (source inspection only) |
| PostgreSQL migration authored | PASS (not applied) |
| MySQL migration authored | PASS (not applied) |
| Rust compile / rustfmt / Clippy | NOT RUN — `cargo`, `rustc` and `rustfmt` are absent in this execution environment |
| PostgreSQL migration and integration tests | NOT RUN — no configured database endpoint |
| MySQL migration and integration tests | NOT RUN — no configured database endpoint |
| High-cardinality `EXPLAIN` / lock contention / crash recovery | NOT RUN |
| Canonical ExecutionBackend migration to `platform_outbox` | OPEN — routing/topic compatibility is unresolved |

Live tests activate when `EGHIL_TEST_POSTGRES_PLATFORM_URL` or `EGHIL_TEST_MYSQL_PLATFORM_URL` is set to a migrated platform-role database. A skipped environment-gated test is not evidence of database acceptance.

## Remaining CONT-03 exit work

1. Compile both feature sets (`--no-default-features --features postgres` and `--no-default-features --features mysql`) and the normal workspace; fix all compiler, formatting and Clippy findings.
2. Apply each migration to a clean DB and an upgrade DB; test rollback and role grants.
3. Execute the live tests with actual platform credentials, including the authored multi-tenant isolation, same-tenant duplicate rejection, cross-tenant idempotency isolation, concurrent claim, caller-transaction savepoint and pre-established PostgreSQL tenant-context tests.
4. Run query plans and lock/throughput tests at realistic row counts; confirm aggregate-head lookups remain bounded.
5. Define and implement compatibility between the legacy `OutboxMessage { event, topic, payload }` path and the new `OutboxRecord` path, then wire domain writes and `platform_outbox` appends into the canonical execution transactions.
6. Reconcile DB index/retention sizing, idempotency-key retention, dead-letter stream-unblock policy and operational repair procedures.

CONT-04 publisher certainty/heartbeat and CONT-05 durable inbox work remain separate increments.
