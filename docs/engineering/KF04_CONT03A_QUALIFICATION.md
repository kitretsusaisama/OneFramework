# KF04 CONT-03A — Native build and database qualification

**Status:** source qualification prepared; native qualification blocked in the current execution environment.

## Scope

CONT-03A qualifies the PostgreSQL and MySQL implementations of the `platform_services::events::OutboxStorage` contract. It is not complete when source files merely exist. Release evidence must include Rust compilation, static analysis, migrations against real engines, and the live concurrency/rollback tests.

## Implemented source surface

- `PgOutboxStorage` and `MySqlOutboxStorage` implement the fenced storage port.
- Claiming and lease transitions use database clock expressions, row locks and owner/token/status/expiry fences.
- PostgreSQL uses `FOR UPDATE SKIP LOCKED`; MySQL uses InnoDB locking with skip-locked selection.
- Caller-owned batch appends use savepoints so a caught append error cannot leave a committed prefix.
- Idempotency uniqueness is scoped by `tenant_scope_id`; platform scope is separate from each tenant.
- Lease renewal uses the database clock. Expired publishing leases become `Indeterminate`, not retryable by default.
- Topic/routing metadata is persisted by migration `20261121000003_kf04_outbox_topic`.

## Required environment

Use supported, pinned database versions from the project deployment matrix. Provide a dedicated test database and a platform-role URL for each engine:

```powershell
$env:EGHIL_TEST_POSTGRES_PLATFORM_URL = "postgres://..."
$env:EGHIL_TEST_MYSQL_PLATFORM_URL = "mysql://..."
```

The credentials must be suitable for migration and RLS tests. Do not use production credentials. PostgreSQL tests require the platform role and tenant-role behavior to be tested separately. MySQL has no native RLS; test the tenant adapter with least-privilege credentials and verify all tenant predicates.

## Native checks

Run from repository root in native CI after restoring every declared Cargo workspace member:

```bash
cargo fmt --all -- --check
cargo check -p platform-services
cargo check -p adapters --features postgres,mysql
cargo test -p platform-services
cargo test -p adapters --features postgres,mysql --test kf04_durable_outbox_tests --test kf04_durable_inbox_tests
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

The root manifest currently declares `crates/build`, but that path is absent from the inspected archive. Cargo workspace validation is therefore structurally blocked before KF04-specific compilation can be considered trustworthy. Restore the real crate from its authoritative source; do not fabricate a placeholder crate to make the workspace parse.

## Live migration sequence

Apply, using the repository's migration runner and migration ledger:

1. `20261121000001_kf04_durable_outbox` (PostgreSQL and MySQL dialects).
2. `20261121000002_kf04_durable_inbox` (PostgreSQL and MySQL dialects).
3. `20261121000003_kf04_outbox_topic` (PostgreSQL and MySQL dialects).

Verify the topic backfill (`topic = event_type`) and all expected constraints, indexes and RLS policies. Test clean install, upgrade from a populated legacy installation, rollback while all KF04 writers/workers are drained, and re-apply after rollback.

## Required live tests

- Two or more independent workers claim disjoint rows.
- Exact expiry rejects a stale finalization.
- Renewal extends only the live `(id, owner, token)` lease.
- Aggregate sequence `n+1` remains blocked while `n` is not Published.
- Same tenant duplicate idempotency key fails; another tenant may reuse that key.
- Caller-owned append with a partial prefix failure is fully rolled back to its savepoint even when the outer transaction commits.
- PostgreSQL tenant GUC unset/mismatch is rejected for tenant-scoped caller transactions.
- MySQL cross-tenant records are rejected by scoped adapter calls.
- Connection-pool reuse cannot leak tenant authority.

## Evidence and exit criteria

Retain exact database versions, migration checksums, Rust toolchain version, command logs, test results and sanitized query plans. CONT-03A passes only when every required native and live test passes. The current Python source checks are supporting evidence, not a substitute.
