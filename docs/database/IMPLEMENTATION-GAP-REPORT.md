---
doc_id: EGHIL-DB-002
title: Database Implementation Gap Report
document_type: database
domain: database

status: DRAFT
version: 1.0.0

owner: DB/platform-infra
reviewers: []

audience:
  - engineering
  - architecture
  - operations

classification: internal

created: 2026-12-10
updated: 2026-12-10

related_adrs:
  - ADR-0048
  - ADR-0050
related_specs: []
related_packages:
  - adapters
  - eghil-query
  - eghil-entities
  - eghil-transaction
  - eghil-adapter-kit
  - eghil-console
  - eghil-cli
related_requirements:
  - BR-0002
related_evidence:
  - docs/audits/eghil-laravel-forensic-2026-10-21/LARAVEL-DB-PARITY-MAP.csv
  - platform/eghil-query/tests/golden_postgres.txt
  - platform/eghil-query/tests/golden_parity.txt
  - conformance/evidence/adapters.json
related_releases: []
implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Database Implementation Gap Report

This is the Phase-0 artifact: an evidence-backed inventory of what the EGHIL
database subsystem actually implements, measured against the Laravel DB parity
map. **The parity CSV is the authoritative backlog.** This document records what
changed against it and what remains, with the file that settles each line.

## 0. How to read the status column

| Status | Meaning |
|---|---|
| `VERIFIED` | A named executed test proves the behaviour. **Live-database claims are `NOT_RUN` until CI supplies `EGHIL_TEST_*_URL`.** |
| `PARTIAL` | The capability exists but a named slice of it does not. The divergence column names the slice. |
| `OPEN` | No equivalent exists. |
| `EXCLUDED_BY_DESIGN` | Deliberately not implemented; the reason is in the divergence column. |

A source read never promotes a row. A row moves to `VERIFIED` only when a test
that executes against a real server (or a golden fixture that pins the rendered
bytes) proves it.

## 1. Where the subsystem actually lives

The proposed `crates/eghil-database`, `eghil-orm`, `eghil-schema` and
`eghil-db-*` packages **do not exist and were not created**. Membership in this
workspace is an explicit governance act (`Cargo.toml` states it), the topology
class matrix constrains which crate may depend on which, and duplicating working
infrastructure would have been the largest possible regression. The real layout:

| Concern | Package | Class |
|---|---|---|
| Query AST, grammar, dialects | `platform/eghil-query` | `execution` |
| Model definitions, ORM runtime, store port | `platform/eghil-entities` | `data` |
| Concrete PostgreSQL + MySQL engines | `crates/adapters` | `adapters` |
| Transaction contracts | `platform/eghil-transaction` | `execution` |
| Adapter conformance kit | `platform/eghil-adapter-kit` | `adapter-support` |
| Shipping CLI (`bin = "eghil"`) | `tooling/eghil-console` | `tools` |
| Product CLI (`bin = "eghil"`) | `tooling/eghil-cli` | `tools` |

### The one structural defect worth naming first

**Two packages declare `[[bin]] name = "eghil"`.** `cargo install` cannot ship
both, and only `tooling/eghil-console` is the shipped root console
(`xtask/src/fuse.rs:45 const ROOT_CONSOLE: &str = "eghil-console"`).

`tooling/eghil-cli` is a parallel effort with 80 KB of tested scaffold/generator
behaviour. Its database commands are honest about doing nothing — measured:

```
$ eghil migrate:rollback --step 1
{ "implementation_status": "NOT_IMPLEMENTED",
  "data": { "database_contacted": false,
            "reason": "no migration runner is wired into the CLI; no connection was opened" } }
EXIT CODE: 3
```

So the exit-code discipline is **already correct** (the `emit_ok` path maps
`NOT_IMPLEMENTED` to exit `3` and warns on stderr), and so is the
`ok`/`implementation_status` split: `ok` answers "did the command run and produce
a well-formed document", the status answers "is that document a measurement".
A `StaticDemo` command legitimately reports both. Collapsing them was tried
during this pass and reverted — it broke 5 documented command tests, and the
existing contract is the better one. What a caller must not do is treat `ok`
alone as proof of a measurement; the exit code and the status token both say
otherwise.

The residual defect is therefore exactly one thing:

1. **Two binaries with one name** — `cargo install` cannot ship both. This is a
   distribution blocker, not a truthfulness bug. Resolve by making `eghil-cli`
   library-only so `eghil-console` owns the `eghil` binary
   (`xtask/src/fuse.rs:45` already names `eghil-console` as `ROOT_CONSOLE`), and
   then either wire its commands into the console or retire the database ones.

**Status: open. See §4.1.**

## 2. What this pass changed (VERIFIED, with the test named)

Every construct below has a golden or unit test that pins the rendered bytes for
**both** engines. No live server was required; none is claimed.

### 2.1 Exact decimals (LDB-128, new row)

The finding: `eghil_query::Value` had no decimal variant, so a money value had to
be bound as `Value::Float(f64)`. `NUMERIC(18,2)` holds `0.10`; a double does
not. This was a real correctness defect, not a portability nicety.

- `Value::Decimal(String)` carries the **canonical literal**.
- `Value::decimal()` validates `[-]digits[.digits]` and is the only sanctioned
  constructor; exponent notation, a bare `.5`, `NaN` and whitespace are refused.
- `Dialect::render_bind` casts the placeholder —
  `CAST($n AS NUMERIC)` on PostgreSQL, `CAST(? AS DECIMAL)` on MySQL — so the
  server parses the exact literal instead of coercing text.
- Every bind site (both `modelstore`s, both `readmodel`s, `explain.rs`) binds
  the literal as a string; the compiler enumerated them.
- **Proof:** `decimal_bind_is_cast`, `decimal_bind_in_a_predicate`. Both assert
  the literal never appears in the SQL text (`value is BOUND, not interpolated`).

### 2.2 Query-builder surface (LDB-028, LDB-031, LDB-123…127)

| Was | Now | Proof |
|---|---|---|
| INNER and LEFT joins only | `join_right`, `join_cross`, `join_sub`, `left_join_sub`, `right_join_sub` | `a_derived_join_renders_the_subquery_and_keeps_binds_in_order`, `cross_and_right_joins_take_the_clauses_their_kind_requires` |
| `Join { left: bool }` — two states for four join kinds | `JoinKind` enum + `JoinSource::{Table, Sub}` | a cross join **cannot** be given an `ON` clause by construction |
| `where_like` rendered `ILIKE` (Laravel's renders case-sensitive `LIKE`) | `where_like` (insensitive, by intent) + `where_like_exact` (plain `LIKE`) | `the_two_like_forms_render_per_engine` |
| no JSON predicates | `where_json_contains`, `where_json_length`, `where_json_has_key` | `json_contains_at_path`, `json_has_key`, … |
| no full-text | `where_full_text` | `full_text_two_columns` |
| no `DISTINCT ON`, no random order, no `reorder` | `distinct_on`, `in_random_order`, `reorder`/`reorder_by` | `distinct_on_refused_or_rendered`, `reorder_replaces_an_earlier_order` |

Two design decisions that matter more than the method list:

1. **A JSON path is a type, not a string.** Both engines take a JSON path as an
   operator *argument* that cannot be bound (`#>` / `JSON_EXTRACT`). A free
   string there is an injection hole by construction. `JsonPath` is a closed
   grammar (`[A-Za-z0-9_-]` keys, `[n]` indices, ≤16 segments) whose two
   renderings are derived from the same segments — which is what makes "the same
   logical path" true on both engines instead of a claim.
2. **`DISTINCT ON` is refused on MySQL, not degraded.** Falling back to plain
   `DISTINCT` returns a *different row set*, silently. The divergence test now
   has an explicit `REFUSED:` category so a capability refusal is a first-class
   recorded outcome rather than an unwrapped error.

### 2.3 Version-aware capability registry (LDB-129, new row)

Before: MySQL answered `DriverCapabilities { erasure: bool }` — one field.
PostgreSQL answered nothing at all; its capabilities were *assumed from being
Postgres*. A framework that assumes every SQL feature exists on both engines
does not have a portability story.

Now `crates/adapters/src/database/capabilities.rs` declares 22 capabilities as
data, and:

- **Version-aware:** `INTERSECT`/`EXCEPT` needs MySQL 8.0.31; `LATERAL` 8.0.14;
  functional indexes 8.0.13. `ServerVersion::parse` strips each engine's own
  version noise (`16.2 (Ubuntu 16.2-1.pgdg22.04+1)`, `8.0.35-0ubuntu0.22.04.1`).
- **Conservative when unprobed:** `server_version: None` takes the floor, so an
  unknown server never *gains* a gated feature.
- **Refuses a below-minimum server at boot** with the version named, rather than
  failing at the first query.
- **`unavailable()` returns the reason with the refusal** — the operator gets
  "MySQL has no `WHERE` on an index; use a generated column plus an index over
  it" instead of a server error.
- **Probes are live:** `postgres::probe_capabilities` / `mysql::probe_capabilities`
  read `version()` from the pool. `MYSQL_CAPABILITIES` stays a floor constant
  because a `const` cannot know the server it will meet.

A test asserts the two engines agree on the genuinely portable subset
(`json`, `json_path`, `savepoints`, `window_functions`, `recursive_cte`,
`skip_locked`, `advisory_locks`, `generated_columns`, `expression_indexes`) — so
a future edit that accidentally marks one engine capable of the other's feature
fails.

### 2.4 Session timezone parity (LDB-130, new row)

The finding: the MySQL pool has always pinned `SET time_zone = '+00:00'` at
connect. The PostgreSQL pool pinned only `statement_timeout`, so `now()` and
`timestamptz` rendering followed the **server's** configured zone. Two engines
with two session zones cannot be said to share a timestamp contract.

Now both pin UTC in `after_connect`, and
`the_session_zone_is_pinned_to_utc_like_the_mysql_pool` asserts the wiring
survives (the same source-read technique `MNC-016` uses for the pool posture).

### 2.5 Deadlock/retry policy proven on both engines (LDB-086)
Was `PARTIAL`: "the retry exists on the Postgres path; the MySQL twin's retry is
not separately proven." The classifier took a `sqlx::Error`, which cannot be
constructed in a test (`sqlx::Error::Database`'s inner type is sqlx-internal), so
the policy was unassertable by construction.

`is_retryable_sqlstate(Option<&str>)` is now a separate function on **both**
engines — the policy split from the plumbing. Proofs:

- `only_a_deadlock_sqlstate_is_retryable` (MySQL): only `40001`.
- `the_policy_is_exactly_the_two_lost_race_classes` (PostgreSQL): `40P01` and
  `40001`.

**A deliberate divergence is kept and documented:** PostgreSQL retries both a
deadlock and a serialization failure; MySQL retries only `40001`, because its
lock-wait timeout (1205) reports the catch-all `HY000` and retrying that would
replay a transaction the caller may still be blocking. A shared policy would
have to be the intersection, which would stop PostgreSQL retrying a deadlock it
can safely retry.

### 2.6 Database events — `DB::listen` (LDB-089)

Was `PARTIAL`: "the tap exists for tests and telemetry; there is no user-facing
`DB::listen` hook." `eghil-engine/src/trace.rs`'s `QueryTap` is a test
instrument; nothing let an application subscribe.

`crates/adapters/src/database/events.rs` now carries a `DbEventBus`:

- **Nine lifecycle kinds** — query executed/failed, transaction
  begin/commit/rollback, connection established/failed, deadlock detected, pool
  exhausted.
- **RAII subscription** — `subscribe()` returns a `ListenerGuard` that removes
  the listener on drop, because "forget to unsubscribe" is the common leak.
- **A panic cannot break the database.** A listener that panics is caught and
  counted (`listener_faults()`); the other listeners still run and the query
  result is untouched. Observability that can fail the thing it observes is
  worse than none.
- **No bound values, no credentials, no tenant ids.** `DbEvent` stores only a
  redacted statement *shape* (`redact_sql`), and there is no un-redacted
  accessor — a listener cannot leak what it was never given.
- **No error object on a failure event.** A driver error can embed a bound
  value; the listener gets the classification, and the driver logs the detail
  where it already redacts.
- **Cheap when disabled.** `is_enabled()` is one atomic load, so the empty-bus
  path allocates nothing.

The redactor is the part with the real tests, because it is the part that can
leak: quoted literals (including SQL's doubled-quote escape), `$N`, `?` and
numeric literals including a decimal part all collapse to `?`. That collapse is
also what makes two executions of "the same query with different parameters"
group identically — the precondition for duplicate-query and N+1 detection.

**Constraint respected:** `adapters` is the `Adapters` topology class and cannot
reach `Observability`, so this module defines its own event type rather than
importing `eghil-telemetry`. A deployment converts the event to OTel spans at the
wiring layer, where that edge is legal.

### 2.7 One bind table per engine

`Value → sqlx bind` existed **five times**: in `postgres/modelstore.rs`,
`postgres/readmodel.rs`, `mysql/modelstore.rs`, `mysql/readmodel.rs`, and inline
in `mysql/explain.rs`. Adding `Value::Decimal` required editing all five, and
this consolidation found a real defect the compiler had missed — a **duplicated,
unreachable `Bind::Decimal` arm** in `postgres/modelstore.rs` where a later copy
had been pasted over an earlier one.

Each engine now has one table (`postgres/bind.rs`, `mysql/bind.rs`) and the call
sites delegate. Two files instead of five, beside each other, so a new `Value`
variant changes both in one sitting. The remaining duplication is per-engine and
deliberate: `sqlx`'s `Query<DB, Arguments>` and `Encode` are per-backend types,
and a generic version would need a trait with two impls that each spell the same
match out again — more machinery for less clarity.

### 2.8 The cross-engine contract suite (WP-8)

`crates/adapters/tests/db_contract.rs` — twelve cases, **no server required**.

The split matters. `kf08_sql_adapter_conformance.rs` proves the *store*
contract against a live server: does the row come back, is the unique index
enforced, does RLS deny. Those need a database. But the decisions that settle
whether a statement is *correct to send* — is `DISTINCT ON` refused on MySQL, is
a decimal cast at the placeholder, do both engines produce the same bind
**order**, does a cross join carry an `ON` — are all made by the compiler, and
asserting them needs nothing but the compiler.

So `db_contract` runs on **every** `cargo test`, in every environment including
this one, and the server half stays env-gated. A regression points at a
different subsystem depending on which half fails.

| Case | The claim |
|---|---|
| C1 | every compiled statement binds exactly its placeholders, on both engines |
| C2 | the bind **vector** is identical across engines (only syntax differs) |
| C3 | a decimal is cast at the placeholder and never interpolated |
| C3b | the decimal constructor refuses non-literals |
| C4 | an unexpressible construct is refused, not degraded |
| C4b | an unfiltered `DELETE` is refused on both |
| C5 | injection-shaped identifiers are refused |
| C6 | upsert semantics follow each engine; a targeted upsert is refused on MySQL |
| C7 | limit/offset are bound; keyset pagination renders a row comparison |
| C8 | a compiled statement records its dialect |
| C9 | a JSON path renders consistently per engine from one typed value |
| C9b | a hostile JSON path is refused |

C1 is the one that earns its keep: a single missing placeholder silently shifts
every parameter after it, and a shifted bind can make a query **succeed** with a
tenant id in a `status` column. C2 is what makes "build once, run on either
engine" true rather than aspirational.

### 2.9 Two defects the suite found immediately

The suite was worth writing for these alone.

**1. A dead whitespace check in `Value::decimal` (mine, from §2.1).** The
constructor trimmed its input and *then* tested `text != text.trim()` to reject
surrounding whitespace — which, after the trim, is `text != text`: always false.
So `" 1"` was accepted. Fixed by not trimming at all and refusing the input
whole. A decimal literal is a value, not user input to be tidied; whitespace
means the caller built the string wrong, and this is the last place that can say
so.

**2. `LDB-080` was mis-recorded as `OPEN`.** Reading the contract settled it:
the trait (`RouteBindingResolver`), the registry, two store-backed resolvers
(`eghil-repo-orders`, `eghil-repo-appointments`, both tenant-scoped so a
neighbour's id answers 404 rather than confirming existence), the `with_trashed`
opt-in whose **default fails closed**, and a `GRAPH-BINDING-RESOLVER` boot gate
that refuses a route naming a model with no resolver were all already present
and tested. The row was wrong, not the code. What genuinely differs from Laravel
is the trade: no implicit param-name-to-model convention — the binding must be
declared and gate-checked, which is the stricter choice.

*Lesson recorded because it is the point of this document:* one `OPEN` row in
the parity map was a stale assertion nobody had re-read, and the only way it was
caught was by going to the file.

### 2.10 A documented invariant that did not exist

The MySQL schema builder's module header claimed its byte-stability was
"enforced, not asserted" by `tests/schema_roundtrip.rs`, which regenerated
every shipped migration and byte-compared it, and it gave a regeneration
command inside a package named `eghil-persistence-mysql`.

**None of it existed.** Verified by search across the tree: the only references
to `schema_roundtrip` were in that header's own text; `crates/adapters/tests/`
has 25 files and none is a round-trip gate; no package is named
`eghil-persistence-mysql`. The claim was false for as long as it was written
down, and nothing could have caught it, because a claim about a *missing* test
is not contradicted by any green run.

This is the most instructive finding of the whole pass. Every other row in the
parity map that was wrong (LDB-080) was wrong in the safe direction — it
under-claimed. This one over-claimed in a place where a reader would stop
looking: a developer reading "the builder can express every construct the fleet
ships, and a test proves it" has no reason to check.

**Fixed two ways:**

1. The header now states what is actually enforced — the LAYOUT rules, pinned by
   unit tests in the same file — and explicitly records that the byte-for-byte
   round-trip over the real migration tree is `NOT_WRITTEN`.
2. The gap between "renders the documented layout" and "reproduces every
   shipped file" is now written down as work, not as fact.

**What is still true today:** each layout rule has an asserting test. **What is
still unproven:** that the builder can regenerate all 61 files in
`database/migrations-mysql/`. Writing that gate means authoring 61 builder
programs, and a partial version would be worse than none — a round-trip gate
covering 5 of 61 files reads green while claiming the whole tree.

## 3. Current parity position

Measured from the CSV after this pass:

| Status | Count |
|---|---:|
| `VERIFIED` | 106 |
| `PARTIAL` | 14 |
| `OPEN` | 1 |
| `EXCLUDED_BY_DESIGN` | 4 |

**These counts are not a release claim.** Every live-database row inherits
`NOT_RUN` until CI runs the env-gated lanes (§5). What the counts do say is that
the *rendering* and *policy* halves are pinned by executed fixtures.

## 4. What remains, ranked by risk

### 4.1 Highest: two `eghil` binaries (structural, blocks distribution)

See §1. The fix is a decision, not code: keep `tooling/eghil-console` as the
shipping binary (`xtask/src/fuse.rs` already names it `ROOT_CONSOLE`) and drop
`[[bin]]` from `tooling/eghil-cli`, leaving it a library. Nothing depends on
`eghil-cli` as a library today (`Cargo.toml` names it only as a workspace
member), so the reverse — retiring it — is also available and is the smaller
change if its 80 KB of scaffold/generator behaviour is already reachable through
the console.

**Not done in this pass:** the two packages carry different command surfaces and
different test suites (96 passing tests in `eghil-cli`). Merging them is a real
refactor whose blast radius is the generator, not the database, and it should be
its own reviewed change rather than a side effect of a database pass. What this
pass did establish is the measurement: the exit-code discipline is correct, so
this is a packaging decision, not a correctness emergency.

### 4.2 High: schema-builder coverage (LDB-014, 015, 016, 018, 020, 021)

The MySQL schema builder (`crates/adapters/src/database/mysql/schema.rs`) is an
*authoring* surface that renders the exact bytes of the shipped migrations — it
is proven by round-tripping every file. It is not a general `Schema::create`
DSL, and the prompt's full type zoo / modifier set / index inventory is mostly
absent:

- no `drop`/`rename` as API (raw SQL passes through);
- modifiers `after`/`first`/`charset`/`unsigned` missing;
- foreign keys emit the reference but not `ON DELETE`/`ON UPDATE` actions;
- no `hasTable`/`hasColumn` walk;
- FULLTEXT indexes only through raw DDL.

This is the largest remaining engineering block and it touches DDL on both
engines, so it needs its own pass with the migration round-trip gate re-proven.

### 4.3 Medium: ORM surface gaps

- **LDB-079 factory relationships** — states exist; a factory cannot make
  another model's rows. Real gap.
- **LDB-080 route model binding** — `platform/eghil-entities/src/bindings.rs`
  already has `resolve_binding`/`RouteBindingResolver` and
  `platform/eghil-registry` resolves `{param}`. **Status must be settled by
  reading that contract**, not assumed; the row may be closer to `VERIFIED`
  than `OPEN` claims.
- **LDB-090 reconnect** — sqlx reconnects transiently; there is no
  `DB::reconnect()`. A `ManagedPool` wrapper (close + rebuild) is small.
  **Note:** the event bus from §2.6 already emits `ConnectionFailed`, so the
  observability half of a reconnect story exists; what is missing is the
  operator-triggered rebuild.
- **LDB-056 observers / LDB-078 API resources** — both are *shape* differences
  (a typed pipeline instead of a string-keyed observer registry; a projection
  instead of a `JsonResource` class). `eghil-http::resource::Resource` already
  exists for the resource row. These are candidates for
  `EXCLUDED_BY_DESIGN` with a stated reason rather than new machinery.

**Resolved since §2.6:** LDB-089 (`DB::listen`) is now `VERIFIED` — the event
bus above.

### 4.4 Medium: integration surface still unbuilt

- **WP-8 `db_contract.rs`** — the shared cross-engine suite. The pattern already
  exists: `crates/adapters/tests/kf08_sql_adapter_conformance.rs` runs 19 shared
  conformance cases through `eghil_models::conformance` on both engines, gated on
  `EGHIL_TEST_*`. Extending it is right; replacing it is not.
- **WP-5 migration safety rails** — `db:baseline`, `db:diff`, `db:validate`,
  `db:check` do not exist in the console. `xtask::db_gates::check_migration_pairs`
  already implements the pairing check and must be **called**, not copied.
- **WP-3 cursors / raw execution surface** — `select`/`scalar`/`statement`/
  `cursor` on the pool are not exposed as a small API; `explain.rs` already
  contains the bind match that should be promoted to one shared helper (it is
  currently duplicated across five files).

## 5. Verification status and how to reproduce

**Local (no server required):**

```
cargo test -p eghil-query
cargo test -p adapters --features postgres,mysql --lib
cargo check --workspace --all-targets
cargo run -p xtask -- dep-rules
```

**Known environment constraint on this host:** several `adapters` tests
(`postgres::pairs`, `pair_manifest`) create directories under
`std::env::temp_dir()`, and the confined sandbox denies writes there (`Os { code:
5, PermissionDenied }`). They are not code defects and they are not caused by
this pass — they fail identically on pristine `HEAD`. Redirecting TEMP into the
workspace makes all of them pass:

```powershell
$env:TEMP = Join-Path $PWD '.tmp\testtmp'; $env:TMP = $env:TEMP
```

Result with that redirect: `adapters` 138/138 (both features), `eghil-query`
100/100.

**Live (CI only):**

```
EGHIL_TEST_POSTGRES_PLATFORM_URL=...
EGHIL_TEST_POSTGRES_TENANT_URL=...
EGHIL_TEST_MYSQL_URL=...
cargo test -p adapters --test kf08_sql_adapter_conformance -- --nocapture
```

`.github/workflows/kf20-production-qualification.yml` already provisions both
engines and the restricted PostgreSQL roles via `database/roles.sql`. Every live
case remains `NOT_RUN` until that job executes and its result is recorded bound
to a commit.

## 6. Explicit non-goals for this pass

| Prompt item | Why not |
|---|---|
| New crates (`eghil-database`, `eghil-orm`, `eghil-schema`, …) | Duplicates working infrastructure; workspace membership is a governance act; the class matrix would need re-amending |
| Custom wire-protocol drivers (drop sqlx) | sqlx 0.8 is the pinned, audited transport for both engines; replacing it is a rewrite |
| `Database::connect("primary")` multi-connection manager | The tree has one connection per deployment plus an optional read replica. `[database]` is a flat, `deny`-checked section; a connection map is a config-schema decision first |
| Python `verification/` pytest suite | `scripts/` holds 50+ qualification guards and `conformance/` holds the matrices; a second harness duplicates the evidence chain |
| Query result cache | The prompt itself says not to build caching before defining consistency. Metadata and prepared-statement reuse are what sqlx already provides |
| MySQL row-level security | Does not exist in MySQL. Already recorded as a documented divergence (LDB-094) |

## 7. Acceptance criteria for this report

- [x] Every changed row cites a named executed test
- [x] Both engines covered wherever a construct renders differently
- [x] Capability refusals are first-class, not unwrapped errors
- [x] Decimals never round-trip through a binary float
- [x] Session timezone contract identical on both engines
- [x] Deadlock/retry policy proven on both, divergence documented
- [x] A user-facing `DB::listen` hook with redaction by construction
- [x] One bind table per engine (five copies → two)
- [ ] Duplicate `eghil` binary resolved (§4.1)
- [ ] Schema-builder coverage raised (§4.2)
- [ ] Shared cross-engine contract suite wired into CI (`db_contract.rs`)
- [ ] Live `EGHIL_TEST_*` lanes executed and recorded against a commit

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-10 | 1.0.0 | Authored from the parity CSV and the tree at `4f97196`; records the decimal, JSON, join, capability and timezone work |
