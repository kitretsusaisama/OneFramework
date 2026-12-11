---
doc_id: EGHIL-SUB-008
title: Data and Adapters Subsystem
document_type: subsystem
domain: subsystem

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - operations

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs:
  - ADR-0048
  - ADR-0049
  - ADR-0050
related_specs: []
related_packages:
  - adapters
  - eghil-entities
  - eghil-query
  - eghil-transaction
  - eghil-adapter-kit
related_requirements:
  - BR-0002
related_tests: []
related_evidence:
  - conformance/kf12/adapter-capability-matrix.json
  - conformance/kf12/failure-mode-matrix.csv
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Data and Adapters Subsystem

Persistence, transactions, and the adapter contracts that isolate the framework
from a specific engine.

**Implementation status: `SOURCE_PRESENT`.** `crates/adapters` holds the
concrete engines. 62 PostgreSQL migrations and a separate MySQL tree exist. No
live database run is recorded.

## 1. Executive summary

The framework talks to databases through adapter contracts. PostgreSQL and MySQL
are both supported *in source*. Neither is **qualified**, and the two are not
proven equivalent — which matters most for tenant isolation, where they use
different mechanisms.

## 2. The central rule

> Treat each database adapter independently until conformance proves equivalent
> guarantees.

This is not stylistic caution. PostgreSQL enforces tenant isolation with
Row-Level Security *inside the database*. MySQL uses tenant schema and
principal-pool routing *in the application*. A guarantee established on one
establishes nothing about the other.

## 3. Migration surface

| Tree | Files | Engine |
|---|---:|---|
| `database/migrations/` | 62 | PostgreSQL |
| `database/migrations-mysql/` | parallel tree | MySQL |
| `database/migrations-pairs/` | up/down pairs | Both, reversible |
| `database/rls/` | policies | PostgreSQL only |
| `database/tenant-migrations-mysql/` | tenant schema shipment | MySQL only |
| `database/seeds/`, `database/provisioning/` | seed and role provisioning | Both |

`cargo xtask migration-pairs` checks the up/down pairing; `cargo xtask rls-sync`
checks RLS policy coverage. Both are `SOURCE_PRESENT`; neither is recorded as run.

`README.md` records the MySQL tenant shipment covers **11 of 64** derived
relations; **53 remain outside it** pending ownership and dependency review.
That is a substantial, project-acknowledged gap.

## 4. Why "a migration file exists" proves nothing

A migration file is a *statement of intent about a schema*. It does not prove:

- that it applies cleanly;
- that it applies in the same order on a fresh database as on an existing one;
- that its down migration restores the prior state;
- that RLS policies attached to its tables are correct;
- that the schema matches what the Rust code expects.

All five require running it against a real database. **`NOT_RUN`.**

## 5. Transactions

`eghil-transaction` defines the boundary. The property that matters is that a
business operation and its outbox write share one transaction — see
`docs/subsystems/durable-execution.md` §4.

**Not established:** isolation level, behaviour under serialization failure,
or whether a retry is idempotent.

## 6. Connection pooling

`crates/adapters/src/database/connection_pool.rs` cites `ADR-0050`. The pool is
where a tenant-scoped handle must be minted — a shared pool used without a
tenant context is exactly the cross-tenant hazard described in
`docs/subsystems/identity-and-tenancy.md` §4.

`README.md` §KF10 records that "the platform-global MySQL model/read-model
wrappers fail closed for tenant access rather than using a shared-pool
fallback." Failing closed is correct. It also means an un-migrated consumer
gets an error rather than data.

## 7. Adapter capability matrices

`conformance/kf12/adapter-capability-matrix.json` (54 KB) and
`conformance/kf12/failure-mode-matrix.csv` (223 rows) record the intended
capability and failure surface per adapter.

These are **declarations**, not results. The project's own record states that
"the 23 shared fixtures and 223 failure-mode rows remain `NOT_RUN`".

## 8. Failure modes

| Failure | Expected | Verified |
|---|---|---|
| Database unreachable | Operation fails; retry per policy | Not established |
| Connection pool exhausted | Backpressure or error, not unbounded queue | Not established |
| Serialization conflict | Retry if idempotent | Not established |
| Migration fails mid-way | Depends on transactional DDL; PostgreSQL yes, MySQL partially | Not established |
| RLS policy missing on a tenant table | Deny (fail closed) | Asserted; not tested |
| Wrong MySQL tenant pool selected | Reads the wrong schema; database cannot detect | **Not testable at DB layer** |

The last row is the one to worry about: it is a failure the database is
structurally incapable of catching.

## 9. Known limitations

1. No live qualification of either engine.
2. 53 of 64 relations outside the MySQL tenant shipment.
3. Adapter capability matrices are declarations.
4. `ADR-0048`, `ADR-0049`, `ADR-0050` — cited by the adapter code — have no
   documents.

## 10. Open risks

| Risk | Severity |
|---|---|
| Neither database qualified | **Critical** |
| MySQL tenant isolation covers 11 of 64 relations | **Critical** |
| Wrong-pool misrouting is undetectable by the database | High |
| No owner | High |

## 11. What would move this forward

Bring up both engines from `docker-compose.test.yml`, apply every migration from
empty, then run the shared fixture set and a cross-tenant adversarial suite
against each. Record per-adapter results bound to a commit. That converts §8
from expectation to fact for both engines independently.

## 12. Implementation references

| Path | What |
|---|---|
| `crates/adapters/` | Concrete PostgreSQL and MySQL implementations |
| `platform/eghil-adapter-kit/` | Adapter contract kit |
| `platform/eghil-entities/` | Model layer |
| `platform/eghil-query/` | Query execution |
| `database/migrations/` | PostgreSQL schema history |
| `database/rls/` | RLS policies (PostgreSQL only) |
| `conformance/kf12/` | Capability and failure-mode matrices |
| `docker-compose.test.yml` | The test database definition |

## 13. Acceptance criteria

- [ ] PostgreSQL: every migration applies from empty at a named commit
- [ ] MySQL: same, independently
- [ ] RLS coverage verified against every tenant-scoped table
- [ ] Cross-tenant adversarial suite passes on both engines
- [ ] Pool exhaustion behaviour tested
- [ ] A comparative report states where the engines differ
- [ ] An owner assigned

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Authored from source at `7bf91e3` |
