---
doc_id: EGHIL-DB-001
title: Database Engineering
document_type: database
domain: database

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
  - ADR-0050
related_specs: []
related_packages:
  - adapters
  - eghil-entities
related_requirements:
  - BR-0002
related_tests: []
related_evidence:
  - database/migrations
  - database/rls
  - docs/engineering/KF10_MYSQL_RELATION_INVENTORY.json
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Database Engineering

Schema, migrations, isolation and recovery for PostgreSQL and MySQL — treated
independently, because they are not proven equivalent.

## 1. Layout

| Path | Contents |
|---|---|
| `database/migrations/` | 62 PostgreSQL migrations |
| `database/migrations-mysql/` | Parallel MySQL tree |
| `database/migrations-pairs/` | Reversible up/down pairs for both |
| `database/rls/` | PostgreSQL row-level security policies |
| `database/tenant-migrations-mysql/` | Tenant schema shipment (MySQL only) |
| `database/provisioning/` | Role and grant provisioning |
| `database/seeds/` | Seed data |

Two engines, two migration histories, one naming convention.

## 2. The isolation mechanisms differ, and that matters

| | PostgreSQL | MySQL |
|---|---|---|
| What enforces isolation | Row-Level Security inside the database | Tenant schema + principal-pool routing in the application |
| Failure if a policy is missing | Usually deny (fail closed) | Not detectable by the database |
| Failure if the wrong pool is chosen | Not applicable | Reads the wrong tenant's schema |

This is the sharpest risk in the platform. A guarantee proven on one engine
transfers to the other only after an explicit comparative test.

`README.md` §KF10 records that MySQL tenant coverage is **11 relations of 64**
derived from the migration tree; 53 remain outside the shipment pending
ownership and dependency review.

## 3. Migrations

**A migration file is a statement of intent about a schema.** It does not prove
the migration applies, applies in the same order on a fresh database as on an
existing one, or that its down migration restores the prior state.

| Gate | Command | State |
|---|---|---|
| Up/down pairing | `cargo xtask migration-pairs` | `SOURCE_PRESENT` |
| RLS policy coverage | `cargo xtask rls-sync` | `SOURCE_PRESENT` |
| Applies from empty | manual | `NOT_RUN` |

The two xtask gates are real and well-designed. Neither is recorded as having
run at a commit.

## 4. Transaction and durability semantics

`eghil-transaction` defines the boundary; `eghil-jobs` consumes it for the
outbox. The property that matters most:

> A state change and its outbox record are written in the same transaction.

Otherwise a commit can succeed while the publish is lost. Whether that holds on
every write path is unverified — see
`docs/subsystems/durable-execution.md` §4.

**Not documented anywhere:** isolation level, behaviour under serialization
failure, whether retries are idempotent, cascade behaviour on delete.

## 5. Connection pooling

`crates/adapters/src/database/connection_pool.rs` cites `ADR-0050` (no
document). On MySQL the pool is where a tenant-scoped handle is minted, so pool
selection **is** the isolation decision.

`README.md` §KF10 records that platform-global MySQL wrappers "fail closed for
tenant access rather than using a shared-pool fallback." Correct, and it means
an un-migrated consumer receives an error rather than data.

## 6. Backup and recovery

**Nothing is recorded.** No backup procedure, no restore procedure, no RPO, no
RTO, no tested failover, no replication topology.

For a platform positioning as enterprise, this is the largest operational
omission in the tree. It also cannot be closed by documentation: a restore
procedure is only real once it has been executed.

## 7. Query performance

`conformance/performance-ledger.toml` exists (cites `ADR-0030`).
`benchmarks/` exists. No recorded baseline, no query plan review, no index
coverage analysis.

## 8. Known limitations

1. Neither engine qualified.
2. MySQL tenant coverage incomplete (11 of 64).
3. No backup/restore.
4. No documented isolation level or retry semantics.
5. `ADR-0048` and `ADR-0050` have no documents.

## 9. Open risks

| Risk | Severity |
|---|---|
| Cross-tenant read on the unproven engine | **Critical** |
| No backup or restore procedure | **Critical** |
| Migrations never applied from empty | High |
| No owner | High |

## 10. Minimum qualification sequence

1. `docker compose -f docker-compose.test.yml up -d`
2. Apply every PostgreSQL migration from empty; record the order and any error.
3. Apply every MySQL migration from empty, independently.
4. Run `cargo xtask migration-pairs` and `rls-sync`.
5. Seed two tenants; attempt a cross-tenant read on each engine.
6. Take a backup; drop the database; restore; verify row counts and RLS policies.
7. Record every result bound to a commit.

Steps 5 and 6 are the ones that turn this page from description into evidence.

## 11. Acceptance criteria

- [ ] PostgreSQL migrations apply from empty at a named commit
- [ ] MySQL migrations apply from empty, independently
- [ ] Cross-tenant adversarial read refused on both engines
- [ ] Backup and restore executed and verified
- [ ] Isolation level and retry semantics documented
- [ ] An owner assigned

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Authored from `database/` and source at `7bf91e3` |
