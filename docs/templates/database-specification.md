---
doc_id: KELSON-TPL-012
title: Database Specification Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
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
related_adrs: []
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence: []
related_releases: []
review_cycle: on-change
---

# Database Specification Template

A database specification defines a persisted data model and every rule that
protects it: ownership, roles, isolation, transaction boundaries, migration
policy, integrity constraints, retention and recovery. It is written so that a
schema change can be reviewed against a stated contract instead of against
whatever the current code happens to do.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Scope and engines

| Field | Value |
|---|---|
| Database or schema | {{PLACEHOLDER}} |
| Engine and version | {{PLACEHOLDER}} |
| Packages that read it | {{PLACEHOLDER}} |
| Packages that write it | {{PLACEHOLDER}} |
| Accountable owner | {{PLACEHOLDER}} |
| Migrations live in | `{{path}}` |

Record each supported engine separately where their behaviour differs — a model
verified on one engine is not verified on another.

## 2. Logical schema

The entities, their meaning and their relationships, independent of any engine.

| Entity | Meaning | Identity | Lifecycle | Owner |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

```mermaid
erDiagram
    ENTITY_A ||--o{ ENTITY_B : "{{relationship}}"
```

## 3. Physical schema

| Table | Purpose | Primary key | Row estimate | Growth rate | Partitioning |
|---|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | none / {{PLACEHOLDER}} |

### Columns

| Table | Column | Type | Nullable | Default | Meaning |
|---|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | `{{type}}` | yes / no | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Indexes

| Table | Index | Columns | Type | Supports |
|---|---|---|---|---|
| {{PLACEHOLDER}} | `{{name}}` | {{PLACEHOLDER}} | btree / hash / gin / gist | {{PLACEHOLDER}} |

An index with no named supported query is a write cost with no read benefit.

## 4. Relationships and constraints

| Constraint | Tables | Kind | Enforced by | On delete |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | foreign key / unique / check / exclusion | database / application | cascade / restrict / set null |

State for each invariant whether the database enforces it or the application
does. An invariant enforced only in application code is a data-integrity risk the
moment a second writer exists — including a migration script.

## 5. Ownership and access roles

| Role | Used by | Permitted operations | Cannot |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | select / insert / update / delete / ddl | {{PLACEHOLDER}} |

| Schema object | Owner role | Grants to application role |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

The migration role and the application role are different roles. An application
that can run DDL has no protection against its own bug.

## 6. Isolation and tenancy

| Scoping dimension | Column or mechanism | Enforced by | Bypass path |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | row-level security / query builder / review | {{PLACEHOLDER}} |

State the isolation guarantee precisely: what a query without the scope predicate
is prevented from doing, and which layer prevents it. Name the check that proves
it, and whether that check has run.

## 7. Transactions

| Operation | Transaction boundary | Isolation level | Locking | Failure means |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | read committed / repeatable read / serializable | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

| Deadlock scenario | Detection | Response |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | retry / fail |

## 8. Migrations

| Property | Rule |
|---|---|
| Tool | {{PLACEHOLDER}} |
| Naming | {{PLACEHOLDER}} |
| Direction | forward-only / reversible |
| Applied by | {{PLACEHOLDER}} |
| Reviewed by | {{PLACEHOLDER}} |
| Locking during migration | {{PLACEHOLDER}} |
| Maximum acceptable downtime | {{PLACEHOLDER}} |

| Migration | Purpose | Expand or contract phase | Reversible | Rollback procedure |
|---|---|---|---|---|
| `{{migration_id}}` | {{PLACEHOLDER}} | expand / contract | yes / no | {{PLACEHOLDER}} |

Destructive changes follow expand-then-contract: add, backfill, switch readers,
then remove. A migration that drops a column in one step cannot be rolled back
after the old readers are gone.

## 9. Integrity

| Invariant | Enforced where | Verified by | Detects |
|---|---|---|---|
| {{PLACEHOLDER}} | constraint / trigger / application | `TEST-NNNN` | {{PLACEHOLDER}} |

## 10. Retention and data lifecycle

| Data class | Retention | Deletion mechanism | Legal basis | Verified by |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

State what happens to dependent rows when a parent is deleted, and whether
deletion is soft or physical.

## 11. Backup and restore

| Aspect | Value |
|---|---|
| Backup method | {{PLACEHOLDER}} |
| Frequency | {{PLACEHOLDER}} |
| Retention | {{PLACEHOLDER}} |
| Restore target | {{PLACEHOLDER}} |
| Measured restore time | `{{evidence_term}}` |
| Last restore exercise | {{PLACEHOLDER}} |

A backup that has never been restored is an untested assumption. Record the term
from [the evidence vocabulary](../governance/evidence-vocabulary.md) for the last
restore exercise, and leave it blank if none has been run.

## 12. Performance

| Query or operation | Target p99 | Index used | Measured | Method |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | `{{index}}` | `{{evidence_term}}` | {{PLACEHOLDER}} |

| Capacity dimension | Current | Headroom | Scaling action |
|---|---|---|---|
| Storage | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Connections | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Write throughput | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 13. Operational concerns

| Concern | Handling | Runbook |
|---|---|---|
| Bloat and vacuum | {{PLACEHOLDER}} | `OPS-NNNN` |
| Long-running transactions | {{PLACEHOLDER}} | `OPS-NNNN` |
| Connection exhaustion | {{PLACEHOLDER}} | `OPS-NNNN` |
| Failover | {{PLACEHOLDER}} | `OPS-NNNN` |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
