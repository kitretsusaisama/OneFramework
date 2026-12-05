# RF08–RF18 Remaining Rows — Real-Test Execution Plan

**Purpose.** Every remaining open matrix row, in the order it should be run, with
the exact command that discharges it and the property it must prove. The rule for
this whole plan: **real infrastructure, no mocks, no stand-ins.** A row closes
only when its test runs against a live PostgreSQL 16 / MySQL 8 and passes — or
fails and is fixed. A skipped test, a mock backend, or an `#[ignore]`d lane left
ignored does **not** close a row.

**Snapshot:** 31 of 43 rows pass (`PASS` 26, `PASS_STATIC` 3, `PASS_PYTHON` 2).
The 12 still open are all in this plan.

---

## 0. The blocker is provisioning, not code

**Configuration is `.env`-driven (Laravel-grade, no Docker).** Real connection
strings live in a gitignored `.env`; `.env.example` documents every variable. The
`justfile` loads `.env` natively (`set dotenv-load := true`), so no recipe ever
inlines a secret:

```sh
cp .env.example .env        # PowerShell: Copy-Item .env.example .env
# fill in KEEL_TEST_MYSQL_PLATFORM_URL etc. for a real, migrated database
just test-live              # runs the live outbox/inbox + conformance + fencing lanes
just test-live kf04         # one lane
```

`just env-check` validates the loader (`scripts/env-file.ps1`), including that it
**never overwrites a real environment variable** — so a CI secret is not clobbered
by a stale local `.env`. Values are never printed back; `test-live` shows only the
scheme/host shape. A lane whose variable is unset **skips**, and a skip is not a
pass. This is the supported path; it needs no Docker and no new crate (`dotenvy` is
not in the offline cache, hence the small PowerShell loader).

The live tests for most rows already exist. They are env-gated or `#[ignore]`d so
a developer machine without a database still builds and runs the unit suite. The
work is therefore: **stand up the databases, run the gates, and fix whatever the
first real run exposes.** Do not rewrite tests that already encode the property —
run them first.

### Provisioning (already in the tree)

- `docker-compose.test.yml` — `postgres:16-alpine` on 5432 and `mysql:8.0` on
  3306, both with `tmpfs` data dirs (disposable), healthchecks, and
  `./database/roles.sql` + `./docker/postgres-init/` mounted.
- `database/roles.sql` + `docker/postgres-init/01-roles.sh` — create the
  restricted runtime roles (`kelson_platform`, `kelson_trust_verifier`,
  `kelson_key_agent`) that RLS and tenant lanes require. **RLS rows must run as
  these restricted roles, never as the superuser** — a superuser bypasses RLS and
  makes the test vacuous.
- Migrations: `database/migrations/` (62 files) and `database/migrations-mysql/`
  (61 files).

### Preconditions checklist (the gate before Phase A)

- [ ] Docker available (`docker --version`) — currently **absent** on this
      machine; see "If Docker stays unavailable" below.
- [ ] `docker compose -f docker-compose.test.yml up -d` and both healthchecks
      green.
- [ ] Apply PostgreSQL migrations as superuser, then create roles from
      `database/roles.sql`.
- [ ] Apply MySQL migrations.
- [ ] Export the URLs the tests read (names vary by file — see each phase):
      `KEEL_TEST_POSTGRES_PLATFORM_URL`, `KEEL_TEST_MYSQL_PLATFORM_URL`,
      `KELSON_TEST_POSTGRES_PLATFORM_URL`, `KELSON_TEST_POSTGRES_TENANT_URL`,
      `KELSON_TEST_MYSQL_URL`, plus `DATABASE_URL` / `MYSQL_URL` for the
      `--ignored` fencing lane.
- [ ] Disk headroom for the test build (see §7).

### If Docker stays unavailable

A real external PostgreSQL 16 and MySQL 8 with the same migrations and roles is
equally acceptable — the tests only read a URL. What is **not** acceptable is
SQLite, an embedded stub, or a mock pool. If neither Docker nor a real server can
be provided, these rows stay open and are reported as such; they are not closed
by fiat.

**Environment survey (2026-12-05, this machine):** Docker is absent, but
**MySQL Server 8.0 is installed and running** (service `MySQL80`, listening on
3306) and **PostgreSQL 16 is installed** (`C:\Program Files\PostgreSQL\16`) though
its `bin/` is empty and it is not running — so only MySQL is live. That makes the
MySQL half of Phases A–D runnable locally **once a URL is supplied**; the
PostgreSQL half still needs a built/started server.

Supplying the URL is the whole gate. The project's compose file uses `keel/keel`
on a throwaway `tmpfs` Postgres/MySQL, but those credentials are for the container
the compose file creates, **not** for the host's persistent `MySQL80` server —
using them against the host would be credential guessing and is out of bounds.
The correct inputs are a real `KEEL_TEST_MYSQL_PLATFORM_URL` (and, when it exists,
`KELSON_TEST_POSTGRES_PLATFORM_URL`) for databases seeded with `database/roles.sql`
and the migrations, or an explicit go-ahead to use a specific existing local
account.

---

## Phase A — RF14 (outbox/inbox) : 4 rows, highest value, tests already written

The live tests exist and encode the exact properties. This phase is "run them,
fix real failures."

| Row | Property | Test (exists) | Command |
|---|---|---|---|
| RF14-001 | Domain write + outbox append are one transaction; neither half commits alone | `kf04_durable_outbox_tests::postgres_caller_transaction_savepoint_prevents_outbox_prefix_commit` and its MySQL twin; `kf04_durable_inbox_tests::*_inbox_deduplicates_conflicts_and_rolls_back_effects_atomically` | `KEEL_TEST_POSTGRES_PLATFORM_URL=… KEEL_TEST_MYSQL_PLATFORM_URL=… cargo test -p adapters --features "postgres,mysql" --test kf04_durable_outbox_tests --test kf04_durable_inbox_tests` |
| RF14-002 | Redelivery after a post-delivery crash is idempotent (no double effect) | `kf04_durable_inbox_tests::*_inbox_deduplicates_conflicts_and_rolls_back_effects_atomically` (dedupe) + `*_ordered_inbox_rejects_gaps_and_advances_only_committed_sequences` | same run as above |
| RF14-003 | Same idempotency key, different payload → refused, stored event not overwritten | `kf04_durable_outbox_tests::*_duplicate_idempotency_is_rejected_without_batch_prefix` | same run |
| RF14-004 | Tenant A never sees/claims tenant B's outbox rows | `kf04_durable_outbox_tests::*_tenant_scope_isolation_and_concurrent_claims` (run as restricted roles) | same run, **with roles.sql applied** |

**Done when:** all eight outbox tests and four inbox tests run (not skipped) and
pass on both engines. **If red:** treat as a real defect in the adapter/SQL, fix
it, and re-run — do not adjust the assertion to match current behaviour without
proving the old behaviour was wrong.

**Note on RF14-002:** "crash after external delivery" is modelled by the
dedupe/ordered-inbox tests replaying a delivery; if a true mid-delivery process
kill is demanded, that is the Phase B harness reused with the outbox table — note
it, but the idempotent-receiver contract is the property the row names.

---

## Phase B — RF13 (activation crash + fencing) : 2 rows, needs a process-kill harness

| Row | Property | Existing asset | New work |
|---|---|---|---|
| RF13-001 | A kill between the control `prepared` and `activated` writes leaves no half-activated candidate; restart reconstructs or keeps ingress blocked | `keel-runtime-control/tests/fault_battery.rs` already proves the **in-process** journal lanes (17 tests). The DB-backed multi-process lane is missing. | A harness that: spawns a child process, has it write `prepared`, SIGKILLs it before `activated`, then boots a fresh process against the same DB and asserts ingress is blocked until reconciliation. |
| RF13-002 | An old writer holding a stale fence cannot publish after lease/fence loss | `adapters/tests/kf05_fencing_authority_tests.rs::postgres_allocates_monotonic_tokens_and_rejects_stale_resource_write` (+ MySQL twin) proves fencing tokens at the adapter. | Extend to the **serving publication** boundary: two concurrent activators, the loser's publish is refused. |

**Command (fencing half, after setting `DATABASE_URL`/`MYSQL_URL`):**
`cargo test -p adapters --features postgres --test kf05_fencing_authority_tests -- --ignored`

**Done when:** the child-kill harness demonstrably leaves the DB in the
`prepared`-only state and the reboot refuses admission; and the stale-writer
publish is refused with a named error. **Honest ceiling:** this exercises one DB
and one host; multi-host network-partition races stay out of scope unless a row
names them (none does today).

---

## Phase C — RF15-002 (RLS denies by default) : 1 row

| Row | Property | Requirement |
|---|---|---|
| RF15-002 | With unset or spoofed tenant SQL context, the operation is denied — not silently scoped to a default tenant | Live `kf08_sql_adapter_conformance.rs` lane + adversarial probes, run as the **restricted** role |

**Command:** `KELSON_TEST_POSTGRES_PLATFORM_URL=… KELSON_TEST_POSTGRES_TENANT_URL=… KELSON_TEST_MYSQL_URL=… cargo test -p adapters --test kf08_sql_adapter_conformance`

**Critical:** run as `kelson_platform`/`kelson_tenant`, **not** the superuser.
A superuser bypasses RLS and the test proves nothing. The adversarial probes must
include: no `SET app.tenant_id`, a spoofed `app.tenant_id` for another tenant,
and a `SET` that the policy must still constrain to zero rows.

**Done when:** all three adversarial shapes deny on PostgreSQL and MySQL, run
under the restricted role.

---

## Phase D — RF17-002 (midway migration recovery) : 1 row

| Row | Property | Requirement |
|---|---|---|
| RF17-002 | A migration that fails midway leaves the schema at a valid version, and rollback/forward-fix restores a valid state | Inject a failure between migration steps against a live DB; assert the schema is at a known-good version and the app boots |

**Assets — and a trap to avoid.** `crates/adapters/tests/migration_runner_tests.rs`
drives an **`InMemoryMigrationRunner`**, and `disaster_recovery_tests.rs` builds a
**"Simulated backup snapshot"**. Both are simulations. They are useful for
unit-level ordering logic but are **not acceptable evidence for RF17-002**, which
is specifically about a real schema after a real mid-migration failure. Do not
count them. **New work required:** fault-inject against the actual `sqlx` migrator
(`sqlx::migrate!` / `Migrator::run`) on a live database — abort between migration
files (or inside one via a deliberate failing statement), then assert the real
`_sqlx_migrations` table reflects a consistent version and the app boots.

**Done when:** a forced midway failure against a live PostgreSQL and MySQL is
recovered to a valid schema version, using the real migrator and real
`_sqlx_migrations` state — not the in-memory runner.

---

## Phase E — RF17-001 (release conformance matrix) : 1 row

| Row | Property | Requirement |
|---|---|---|
| RF17-001 | Schema/API/ABI compatibility passes across the *supported skew* | A checked-in matrix binding real predecessor artifact versions, run against live DBs |

**What is already done:** the supported-skew *window logic* is correct and tested
(RF17-003: `VersionMatrix` and `CompatibilityEngine` both bound the ceiling;
`release_conformance_window_tests` green).

**What remains:** a checked-in `docs/refactor/P0/RF17/conformance-matrix.csv` (or
spec fixture) listing N-1 → N binary/module/schema/migration/policy versions, and
a test that drives each entry through `CompatibilityEngine::evaluate` **and** a
live migrate-up/down on PostgreSQL and MySQL. This is a file + a test, buildable
without new dependencies once the DBs exist.

**Done when:** every matrix entry that claims "compatible" is executed against
its predecessor and the supported DB versions — per the acceptance clause, no
level is advertised that was not tested.

---

## Phase F — RF18 (CI + deployment) : 3 rows, needs a remote, not a DB alone

| Row | Property | Requirement |
|---|---|---|
| RF18-001 | The canonical pipeline (metadata/format/build/test/clippy/security/DB) runs on the pinned toolchain and is tied to a commit | A GitHub Actions run against a pushed commit |
| RF18-002 | The release pipeline refuses to promote an artifact whose provenance fingerprint does not match | A workflow-level test of the promotion gate |
| RF18-003 | A failed deployment health gate halts rollout and restores the prior verified generation | A deployment rehearsal (can run locally against the compose DBs) |

**Note:** RF18-001/002 need a real CI run — they cannot be discharged locally.
RF18-003 can be rehearsed locally once RF13's serving/generation machinery and a
DB are up. The existing `.github/workflows/` already has DB service containers and
`--ignored` invocations; RF18-001 is largely "get a green run recorded against a
commit", which is a push + wait, not new code.

---

## Phase G — RF08 governance : 79 + 79 decisions, human-only

Not executable by code. The *reporting* is proven (RF08-003: the inventory cannot
show an unapproved package as approved). What remains is maintainers writing
`accountable_owner` and `canonicality` decisions into
`docs/architecture/constitution/v2/package-ownership.csv`. This plan does not and
should not do that.

---

## 7. Disk and build preconditions

- The test build writes to `~/.cache/kelson/test` (never bare `target/debug`).
  It needs several hundred MB free; C: was at **16 MB** when this plan was
  written, which blocks any build. Clear `~/.cache/kelson/test` (it rebuilds) or
  the worktree `target/` before Phase A.
- Canonical commands keep the WP-CACHE gate honest:
  `cargo test --target-dir "$HOME/.cache/kelson/test" …`.

---

## 8. Definition of "real, tested quality" (applies to every row)

A row moves to `PASS` only when, all true:

1. Its test **ran** against a live PostgreSQL 16 and/or MySQL 8 (not skipped,
   not `#[ignore]`d, not a mock).
2. It ran under the **restricted role** where the row is about tenancy/RLS.
3. The property it names is asserted, including at least one control that would
   fail if the guard were removed (the negative-proof standard already used this
   session for RF15-004 and RF17-003).
4. The command and observed result are recorded in the row's evidence field.

Anything short of this stays `OPEN_*` and says exactly what blocked it. That is
the same rule this plan's own snapshot already follows.
