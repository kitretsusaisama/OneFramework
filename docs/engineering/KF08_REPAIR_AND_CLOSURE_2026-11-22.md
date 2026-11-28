# KELSON KF08 — Repair Increment and Closure Gate

**Date:** 2026-11-22  
**Disposition:** `IN_PROGRESS_NOT_RELEASE_QUALIFIED` / `KF08 = NOT_ACCEPTED`  
**Source baseline:** uploaded `keel-platform-kf06-closure-audit-2026-11-22.zip`  
**Scope:** persistence, PostgreSQL/MySQL dialects, migrations, query engine and ORM.

## 1. Executive decision

The KF08 source has been materially repaired, but KF08 is **not closed end to end**. This increment fixes several source-level correctness defects and adds regression/conformance scaffolding. It cannot establish production acceptance because the environment has no Rust compiler/toolchain or PostgreSQL/MySQL servers, and the workspace itself still references a missing `crates/build` package.

The correct disposition is not “complete”. Newly changed Rust code has not been compiled. The PostgreSQL/MySQL integration tests have not been executed. Database-specific behavior, migration ordering on real servers, lock semantics, RLS roles, DDL recovery, query plans and two-process races therefore remain unverified.

## 2. Repairs applied

### KF08-C01 — Dialect-specific migration inventory

- Added `crates/adapters/src/database/pair_manifest.rs` as the shared manifest-authoritative resolver.
- PostgreSQL resolves `up`/`down`; MySQL resolves `mysql_up`/`mysql_down` for reversible entries. It no longer treats `.mysql.up.sql` as a generic `.up.sql` migration.
- The manifest resolver validates schema version, known top-level and per-entry fields, allowlist ownership metadata, unique logical names, unique numeric SQLx versions, paired MySQL variants, required filenames, symlink/path safety, non-empty SQL, every declared engine variant and a closed-world directory inventory.
- SHA-256 digests are domain-separated and length-prefixed over the selected dialect's up/down bytes.
- The inventory contains 40 logical entries: 24 explicitly allowlisted legacy irreversible entries remain SQLx-owned; 16 reversible entries are pair-runner-owned. All 16 reversible entries have explicit MySQL files.

### Migration execution order and adoption

- Both PostgreSQL and MySQL now filter pair-owned versions out of their SQLx `Migrator` inputs.
- Each orchestrator merges SQLx-owned singles and reversible pairs into one ascending numeric-version event stream. It refuses duplicate versions rather than applying groups in a different order. The orchestrator pre-adopts authenticated legacy pair rows, reserves one positive pair batch number, and passes it to each pair event so all new reversible migrations in one invocation share the documented batch.
- Existing successful SQLx history for a pair is adopted only after the exact dialect up-file SHA-384 matches the SQLx ledger checksum. The pair ledger, SHA-256 pair checksum and adoption state are then recorded. A mismatch or ambiguous previous adoption state fails closed.
- PostgreSQL paired DDL and bookkeeping remain in one transaction per migration.
- MySQL keeps its durable started/failed/completed attempt journal because DDL auto-commits; interrupted attempts block automatic replay.
- Pair rollback on both engines now refuses to cross a later successful forward-only SQLx migration. Such a rollback requires a reviewed restore/rebuild plan rather than leaving a mixed schema.

### KF08-C02 / C05 / C06 — ORM transaction and tenant boundary

- Added adapter-specific `PgModelTransaction` and `MySqlModelTransaction` sessions.
- PostgreSQL transaction begin establishes `kelson.tenant_id` with transaction-local `set_config`; pooled statement transactions also establish/clear the tenant context on the same connection that executes the statement.
- Session operations include `find_for_update`, `insert`, `update_locked`, `delete_locked`, `commit` and `rollback`. The row lock remains attached to the same SQLx transaction. Successful writes populate a session-local identity map; newly inserted rows are recorded as transaction-owned/locked for subsequent unversioned updates.
- Versioned updates require an expected-version compare-and-swap. A MySQL CAS miss returns no updated row instead of reading the current row and making it appear that the caller's write succeeded.
- The legacy synchronous `ModelStore::find_for_update` method is explicitly documented and implemented as a compatibility lookup, **not** as a lock guarantee. Transactional callers must use the adapter session.
- This is not yet a fully integrated cross-adapter Unit of Work: `ModelRuntime::create_many`, observers, audit, outbox and arbitrary business transactions are not all joined by one general transaction contract.

### KF08-C03 / C11 — Raw-query scope and resource bounds

- Added `Select::is_single_source_read()` and enforced it at the PostgreSQL/MySQL raw ModelStore boundary.
- The escape hatch rejects joins, CTEs, derived sources, set-operation branches, raw projections/conditions/having/order expressions and nested subqueries.
- Raw-query execution applies hard limits of 500 rows and 10,000 offset. The regular typed query path remains separate.

### KF08-C07 / C08 — Dialect behavior and MySQL write semantics

- Generic MySQL `ConflictPolicy::DoUpdate` now fails closed. MySQL `ON DUPLICATE KEY UPDATE` cannot honor a supplied conflict target because any unique-key collision can trigger the update. The generic builder no longer emits misleading target-specific SQL.
- The MySQL ModelStore keeps a dedicated target-aware operation: locked lookup by supplied target, plain insert or update by the matched row ID, bounded retry on a concurrent unique-key race, tenant scoping and same-transaction readback. Ambiguous multi-row target matches are rejected.
- MySQL insert/update/readback helper paths use one connection and transaction where a readback is needed. This reduces the stale readback window; it does not create SQL `RETURNING` semantics.

### KF08-C04 — MySQL online DDL safety

- Disabled the unsafe shadow-copy/copy/count/swap fallback. Equal row counts are not proof that concurrent updates and deletes were captured.
- Only the narrow `ALGORITHM=INSTANT ADD COLUMN` path remains enabled. Other existing-table ALTER forms fail closed.
- This is a safety improvement, **not completion of online DDL support**. Several current migration shapes require non-INSTANT ALTER operations; those require a separately designed and qualified blocking-maintenance or write-capture/delta-replay protocol before KF08 can close.

### KF08-C12 — Database adapter conformance lane

- Added `crates/adapters/tests/kf08_sql_adapter_conformance.rs` with environment-gated PostgreSQL platform-role, PostgreSQL restricted-tenant-role and MySQL lanes.
- The test scaffold applies migrations and invokes the shared ModelStore conformance contract, plus session insert/lock/update/delete/commit and independent-connection lock contention checks.
- The scaffold has **not** been compiled or run. A missing environment variable can skip a lane; release CI must make required services mandatory and retain the logs.

## 3. Static verification performed

Command:

```bash
PYTHONPATH=. python3 -m pytest -q scripts/tests
```

Result: **139 passed, 0 failed**.

Scope: Python source guards, migration manifest structure/file consistency, source assertions and audit checks. These tests do not compile Rust, validate SQL syntax on a server, or prove PostgreSQL/MySQL behavior.

Additional source consistency checks in the same suite verify:

- 40 migration entries / 24 legacy irreversible allowlist entries / 16 reversible pairs;
- explicit MySQL up/down variants for all 16 reversible entries;
- byte-identical pair up scripts and their existing SQLx source migrations per dialect;
- unified numeric ordering between pair and SQLx events;
- one reserved pair batch per ordered migration invocation;
- SQLx SHA-384 adoption and SHA-256 pair checksum paths;
- rollback protection against later forward-only migration history;
- PostgreSQL/MySQL ORM transaction-session surfaces;
- adapter test-lane presence;
- raw query restrictions and query caps;
- generic MySQL upsert fail-closed behavior.

## 4. Remaining blockers by original finding

| Finding | Status after this increment | What remains |
|---|---|---|
| C01 — dialect migration selection | **Source repair applied** | Native migration execution on both engines; prove fresh install and upgrade. |
| C02 — row-lock lifetime | **Source repair applied** | Compile and prove two independent connections block/serialize correctly on both engines. |
| C03 — raw-query tenant joins | **Source repair applied** | Native adversarial tenant isolation tests under restricted principals. |
| C04 — unsafe MySQL shadow copy | **Unsafe path disabled** | Implement and qualify safe non-INSTANT migration support; current non-INSTANT ALTER operations intentionally block. |
| C05 — PostgreSQL tenant GUC | **Source repair applied** | Execute with actual `kelson_tenant`, `kelson_platform` and report roles; verify no pooled GUC leakage. |
| C06 — ORM Unit of Work | **Partially repaired** | General cross-adapter transaction interface; integrate `ModelRuntime`, `create_many`, hooks, audit and outbox into one commit boundary. |
| C07 — MySQL upsert semantics | **Source repair applied** | Native multi-unique and concurrency matrix; verify schema/model unique-target metadata constraints. |
| C08 — MySQL write/readback | **Source repair applied in helper paths** | Audit every write path and run two-writer race tests; verify returned image semantics. |
| C09 — MySQL statement deadlines | **Open** | General DML/DDL deadline/cancellation and connection-reuse safety. `max_execution_time` is SELECT-focused; lock wait is not a universal query deadline. |
| C10 — migration ledger/provenance | **Partially repaired** | Dependencies, engine-version constraints, signed actor/build provenance, backup/restore gates and deterministic MySQL operator reconciliation. |
| C11 — raw-query limits | **Source repair applied** | Runtime latency/memory ceilings and cancellation/streaming qualification. |
| C12 — SQL adapter conformance | **Test scaffold added** | Compile and execute PostgreSQL/MySQL suites; expand to migrations, isolation, deadlocks, process interruption, recovery, restore and query-plan evidence. |

## 5. Source navigation and independent repository gates

The following source locations are the implementation anchors for review (line numbers are from this worktree):

| Area | Source location |
|---|---|
| Manifest validation and dialect resolver | `crates/adapters/src/database/pair_manifest.rs:47-385` |
| PostgreSQL ordered migration orchestration and batch reservation | `crates/adapters/src/database/postgres/mod.rs:314-350`; `crates/adapters/src/database/postgres/pairs.rs:330-350` |
| MySQL ordered migration orchestration and batch reservation | `crates/adapters/src/database/mysql/mod.rs:458-490`; `crates/adapters/src/database/mysql/upgrade.rs:279-330` |
| PostgreSQL transaction-bound model session | `crates/adapters/src/database/postgres/modelstore.rs:578` onward |
| MySQL transaction-bound model session | `crates/adapters/src/database/mysql/modelstore.rs:849` onward |
| Raw-query single-source predicate and adapter enforcement | `platform/keel-query/src/select.rs:585`; PostgreSQL store `modelstore.rs:1043`; MySQL store `modelstore.rs:1362` |
| MySQL upsert target fail-closed rendering | `platform/keel-query/src/dialect.rs:350` |
| MySQL online DDL refusal boundary | `crates/adapters/src/database/mysql/online.rs:231-253` |
| MySQL session SELECT deadline | `crates/adapters/src/database/mysql/mod.rs:166-171` |

The independent KF00 integrity script was also run against this exact worktree. It reports **4 blockers and 3 warnings**: missing `crates/build/Cargo.toml`, missing root workspace dependency, missing example dependency, orphan `build@0.1.0` lockfile entry; plus missing Git metadata, Cargo and rustc. It parses 99 manifests and detects 79 declared workspace members. This is an upstream workspace/build gate, not a defect that should be hidden with a fake crate.

The separate KF06 closure script remains blocked as well: PostgreSQL/MySQL recovery commit stores are absent, the timer/deadline/approval/event/recovery/compensation host loops are not wired, the KF06 cross-adapter fixture corpus is absent, and six CONT-06 qualification items remain open. That KF06 status is independent of the KF08 source repairs and remains a platform release dependency.

## 6. Mandatory external qualification

The current environment does not contain `cargo`, `rustc`, `rustfmt`, Docker/Podman, `psql` or `mysql`. Therefore the following commands/results are unavailable here:

```bash
cargo +1.92.0 metadata --locked --format-version 1
cargo +1.92.0 fmt --all -- --check
cargo +1.92.0 check --workspace --all-targets --all-features --locked
cargo +1.92.0 test --workspace --all-features --locked
cargo +1.92.0 clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo +1.92.0 test --workspace --doc --all-features --locked
```

The workspace integrity audit still finds `crates/build` referenced as a workspace member/local dependency although the package directory is absent. Do not add an empty placeholder. Restore the exact crate revision or approve a reviewed retirement/migration ADR that updates all consumers and lockfile through Cargo.

Required database matrix:

1. PostgreSQL supported-version clean install, previous-release upgrade, repeated migration run, rollback refusal/approved restore path, restore/PITR rehearsal and schema checksum verification.
2. MySQL supported-version clean install, previous-release upgrade, repeated run, non-INSTANT DDL maintenance plan, interrupted DDL reconciliation and restore rehearsal.
3. Run under production-like least-privilege roles, including tenant and platform separation; verify RLS behavior and tenant GUC isolation.
4. Execute the same ORM conformance fixture on both real stores; include upsert collisions across multiple unique constraints, stale CAS, row-lock contention, cross-tenant IDs, soft-delete idempotency and concurrent write/readback behavior.
5. Run process-kill, lock timeout/deadlock, network interruption, pool reuse, cancellation, query-plan and representative-load tests. Retain database/server/toolchain versions, command lines and complete logs in an immutable evidence bundle.

## 7. Release decision

**KF08 remains `NOT_ACCEPTED`.** This increment addresses concrete defects and provides an auditable source patch, but native compilation and live PostgreSQL/MySQL execution are mandatory. MySQL non-INSTANT migration support, general ORM Unit of Work, query deadlines and migration provenance/recovery are still incomplete. The missing `crates/build` workspace package blocks the entire workspace build.

No KF08 production-ready, database-parity, online-migration or end-to-end-complete claim is authorized by this increment.
