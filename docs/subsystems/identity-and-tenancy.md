---
doc_id: EGHIL-SUB-004
title: Identity, Authorization and Tenancy Subsystem
document_type: subsystem
domain: subsystem

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - security
  - architecture

classification: confidential

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs:
  - ADR-0039
related_specs: []
related_packages:
  - eghil-identity
  - eghil-scopes
  - eghil-tenancy
  - eghil-policies
  - eghil-elevation
  - eghil-ownership
related_requirements:
  - BR-0002
  - REQ-0003
related_tests: []
related_evidence:
  - docs/architecture/foundation/v1/CONTEXT_TRUST_BOUNDARY.md
  - docs/architecture/foundation/v2/HOST-CONTEXT-ATTESTATION.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Identity, Authorization and Tenancy Subsystem

Who a request acts as, what it may do, and which tenant's data it may touch.

**Implementation status: `SOURCE_PRESENT`.** `platform/eghil-tenancy` is 1,188
lines with 12 `#[test]` functions. No live database qualification is recorded.

## 1. Executive summary

Every request carries a principal, a tenant scope and a set of grants. The
framework's central security claim is that a data access without a tenant scope
**refuses** rather than matching every row.

That claim is enforced by a static check (`SQL-TAUTOLOGY` in `claims.toml`) —
not by a runtime test, and not by a database policy alone.

## 2. The isolation claim, precisely

`claims.toml:no-cross-tenant-tautology`, clause C21:

> A read-model call without a tenant scope refuses instead of matching every row.

Enforced by check `SQL-TAUTOLOGY`, emitted by `cargo xtask dep-rules`, which
scans for SQL that would produce a tautological predicate.

**What this establishes:** the source contains no such query at the commit the
check runs on. **What it does not establish:** that every read path consults
scope, that RLS policies are correct, or that a tenant cannot reach another
tenant's data through a path the scanner does not model.

That distinction is the single most important thing on this page. A static scan
for one anti-pattern is not a tenant-isolation proof.

## 3. Components

| Component | Package | Responsibility |
|---|---|---|
| Identity | `eghil-identity` | Principal, authentication, credential verification |
| Scope | `eghil-scopes` | The resource boundary a grant applies within |
| Ownership | `eghil-ownership` | Which principal owns a resource |
| Policy | `eghil-policies` | Authorization decision |
| Elevation | `eghil-elevation` | Time-bounded, dual-controlled authority increase |
| Tenancy | `eghil-tenancy` | Tenant identity, routing, isolation |

## 4. Two isolation mechanisms, not yet proven equivalent

This is the sharpest technical risk in the platform.

| Engine | Mechanism | Where |
|---|---|---|
| PostgreSQL | Row-Level Security policies enforced by the database | `database/rls/` |
| MySQL | Tenant schema and principal-pool routing | `database/tenant-migrations-mysql/` |

They are **different mechanisms with different failure modes.**

- RLS fails closed at the database: a missing policy is usually a denial.
- Schema routing fails at the application: a wrong pool selection reads the
  wrong tenant's schema and the database cannot tell.

`README.md` records MySQL tenant shipment covers 11 relations from a static
inventory of 64 migration-derived workspace relations; **53 remain outside the
tenant shipment** pending ownership and dependency review. (`SOURCE_PRESENT` for
that statement — it is the project's own record, not a verification.)

Until a conformance suite runs identical adversarial tests against both engines,
**no claim of equivalent isolation is supportable.**

## 5. Authentication

`README.md` records two relevant states:

1. KF09 "remains `NOT_ACCEPTED_BLOCKED` pending secure bootstrap/enrollment,
   delegated effect fencing, credential-reset concurrency, complete federation
   wiring, live Redis/PostgreSQL/MySQL qualification and native Rust
   qualification."
2. Production authorization is **default-deny** until real grants are
   provisioned.

Default-deny is the correct posture. It also means an un-provisioned deployment
denies everything, which is a deployment hazard as much as a security control.

## 6. The fencing gap

`README.md` §KF10 states the principal/membership check "is not yet atomically
fenced with each protected side effect; KF05 remains a required dependency."

In plain terms: the check that a principal may act, and the effect it
authorizes, are not proven to happen atomically. Between them, membership could
be revoked and the effect still applied. **`SOURCE_PRESENT`** for the gap; it is
recorded by the project itself.

## 7. Elevation

Elevation is a time-bounded grant of higher authority, requiring dual control.
The intent is that a support engineer can act as a tenant administrator for a
bounded window, with an audit trail, without a standing grant.

**Not established:** that elevation expires under clock skew, that it cannot be
reused after revocation, or that its audit record is tamper-evident.

## 8. Failure modes

| Failure | Behaviour | Evidence |
|---|---|---|
| Read without tenant scope | Should refuse | Static check `SQL-TAUTOLOGY`; `SOURCE_PRESENT` |
| Expired high-risk policy under control-plane outage | Should fail closed | Listed as `RUN-006` in the acceptance matrix, marked PASSED with no evidence → `NOT_RUN` |
| MySQL pool misrouting | Reads the wrong tenant schema; database cannot detect | Not tested |
| Elevation past expiry | Unknown | `NOT_RUN` |

## 9. Known limitations

1. **53 of 64 relations are outside the MySQL tenant shipment.**
2. Tenant consumers "are not fully migrated" (`README.md` §KF10).
3. The worker fails closed pending an authenticated `JobClaimBroker`
   bootstrap.
4. Key rotation and overlap, and independent trust-root distribution, are
   recorded as not implemented.
5. `ADR-0039`, cited by `platform/eghil-contracts/src/secrets.rs`, has no
   document.

## 10. Open risks

| Risk | Severity | Note |
|---|---|---|
| Cross-tenant read via an unscanned path | **Critical** | The claim is narrower than "tenant isolation works" |
| RLS and schema routing not proven equivalent | **Critical** | Different mechanisms, different failures |
| Principal check not atomically fenced with effects | High | Project-recorded gap |
| Live database qualification never run | High | No PostgreSQL/MySQL run recorded |

## 11. What an operator must verify before trusting this

1. Every read path is scoped. The static check is necessary, not sufficient.
2. RLS policies are present on every tenant-scoped table — check the database,
   not the migration files.
3. MySQL tenant schemas are provisioned for the relations actually used.
4. Grants are provisioned; default-deny means an empty grant table denies
   everything.
5. Adversarial cross-tenant tests have been run on **both** engines.

## 12. Implementation references

| Path | What |
|---|---|
| `platform/eghil-tenancy/` | Tenant identity and isolation |
| `platform/eghil-scopes/` | Scope model |
| `platform/eghil-policies/` | Authorization decisions |
| `platform/eghil-elevation/` | Time-bounded elevation |
| `database/rls/` | PostgreSQL row-level security policies |
| `database/tenant-migrations-mysql/` | MySQL tenant schema shipment |
| `claims.toml` | `no-cross-tenant-tautology` claim |
| `README.md` §KF09, §KF10 | The project's own recorded gaps |

## 13. Acceptance criteria

- [ ] Adversarial cross-tenant tests pass on PostgreSQL at a named commit
- [ ] The same tests pass on MySQL
- [ ] A comparative report establishes where the two mechanisms differ
- [ ] Principal check and side effect are fenced atomically
- [ ] Elevation expiry is tested under clock skew
- [ ] An owner accepts this page

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Authored from source and the project's own records at `7bf91e3` |
