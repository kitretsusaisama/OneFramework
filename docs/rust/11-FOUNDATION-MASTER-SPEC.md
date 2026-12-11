# Foundation Master Specification

**Status:** normative for the foundation layer, descriptive elsewhere.
**Scope:** the trusted computing base (the `eghil-core` package, published as
`eghil_foundation`), the security planes and execution profiles above it, and the
identifier namespaces the whole platform is checked against.

This document is the anchor several gates point at. It is not a design essay: the
sections below are the statements the analyzers and the acceptance register are
held to, and §14 is the published namespace the `cargo xtask gates` boundary
check reads. Nothing here claims that a run happened — see §16.

---

## 1. The foundation layer is the trusted computing base

The foundation layer holds typed identifiers, the `AppError` protocol, security
planes, execution profiles, revision domains, the delta ledger's primitives,
money, clock, locale and deadline handling, and the secret types. Everything
above it may depend on it; it may depend on nothing above it, and on a pinned
minimal external set.

The dependency rule is a *layer* rule, not a suggestion:

- the foundation depends on its own modules plus the reviewed external set;
- no foundation module may reach an adapter, an engine, an operator internal or
  an application module;
- a violation is a build-graph violation, so `cargo xtask dep-rules` reports it
  before anything is compiled.

## 2. Planes

Three planes partition authority. A plane is not a role and not a tenant: it
describes *what kind of state* the current execution may touch.

| Plane | May read | May write |
| --- | --- | --- |
| Edge | ingress, routing, cache, read-sync | nothing that is tenant business state |
| Platform | identity, provisioning, registries, release state | platform state; no implicit tenant authority |
| Tenant | business resources | its own tenant's business state; no platform state |

Crossing a plane requires a new execution, not a flag. A tenant-plane execution
demands a resolved tenant; a platform-plane execution has no tenant at all, and
the context type makes the absence explicit rather than defaulting one into
place.

## 3. Execution profiles

A profile is a reusable semantics package: transaction posture, concurrency
strategy, retry policy, idempotency requirement, delta requirement, audit
requirement, timeout. Developers declare a profile; engineering policy is encoded
once here instead of re-implemented per feature.

The declared kinds are `READ`, `COMMAND`, `FINANCIAL`, `INVENTORY`, `WORKFLOW`,
`BATCH`, `REPORT`, `SYSTEM` and `REPLAY`. Concurrency is one of
`OPTIMISTIC` (version-column compare-and-swap), `PESSIMISTIC` (row locks) or
`SERIALIZED` (centralized sequencing for global operations such as a financial
close).

Retry is bounded and never blind: only errors marked retryable may be retried,
and the backoff is deterministic exponential with a fixed base and cap so a test
can assert the schedule rather than sleep through it.

## 4. Execution context

One immutable context per execution. It carries the execution id, the
correlation and causation ids, the trace id, the plane, the principal, the actor,
the tenant (absent on the platform plane), the frozen scope snapshot, the
ownership snapshot, the authorization and feature revisions, the profile, the
deadline, the locale and IANA timezone, the credential's narrowed abilities, and
the pinned runtime generation.

It is constructed through a builder that fails closed:

- no principal, no context;
- the tenant plane requires a tenant context;
- a tenant-plane mutation requires a resolved scope snapshot;
- the reserved system tenant cannot host a tenant-plane execution.

The value is handed around behind an `Arc`, exposes its fields through an
immutable projection, and deliberately has no mutable deref. Authority-bearing
state cannot be changed through a reference someone was given.

Two provenance states are distinguishable and one of them is dangerous: a context
rebuilt from a versioned DTO is marked as a guest snapshot and must not cross
host execution or persistence boundaries. Deserializing that DTO authenticates
nothing.

## 5. Authority is derived, never copied

An identifier that appears in a request body, a header or a DTO is a *claim*. The
host authenticates the caller, resolves the membership edge, and issues a
verified context; only then is a tenant id authority. The check that turns a
context into tenant authority fails closed when the host attestation is absent or
its admission lease has expired.

This is the single rule the tenancy gates are a special case of: a query that
"forgot" the tenant scope is not a code-review finding, it is the failure the
framework exists to make impossible.

## 6. Revision domains

Each domain carries its own monotonic revision so a cache can be invalidated by
domain rather than by guess: authorization, feature flags, tenant, platform,
module, schema, and the delta sequence. A context pins the revisions it was
authorized under, which is what makes an authorization decision reproducible
after the fact.

## 7. Determinism and time

Instants are UTC; display and business-day arithmetic use the context's IANA
timezone. The clock is injectable, and providers read the injected clock rather
than wall time, so a lane can assert an expiry without sleeping. Reproducible
builds pin their timestamps from `SOURCE_DATE_EPOCH` rather than the host clock.

## 8. Failure classification

Errors carry a category, a severity and a retryability, not only a message. Four
boundaries are named — ingress, execution, persistence and transport — and each
has a small set of permitted failure templates, so a transport concerns cannot
masquerade as a validation error. An internal failure that reaches a guest is
answered with a fixed envelope rather than the internal detail.

## 9. The dependency rule, restated

The foundation layer's dependency rule is checked, not documented: the analyzer
reads member manifests and folder classes and refuses an edge that crosses a
layer boundary. Until the edges are declared, the analyzer has nothing to check,
which is why topology classes are themselves a gate.

A crate that is not a workspace member is not exempt — it is simply outside the
analyzer's reach, and the fused distribution's own closure fence is what covers
the published side.

## 10. Feature and flag discipline

A flag is a runtime decision, not a build decision, unless it is a *capability*
of the distribution. The distribution's stable feature names are `realtime` and
`experimental-ai`; default features are empty, and a generated project's manifest
works unchanged against either the workspace path or the fused package because
the feature names match.

An AI capability that ships behind a feature must not become reachable through
the default surface, and a stock module that needs it must declare it.

## 11. Persistence posture

Models are declared as data — identity, table, columns, relationships, tenancy
posture — and the store port is *semantic* CRUD over validated records rather
than raw SQL. That choice is what lets a backend swap leave domain code alone,
and it is what puts tenant scope and the soft-delete veil in the store instead of
in the caller's discipline.

Two contracts follow from it: the raw write primitive carries no trash veil, so
the veil must live one layer up; and a store that cannot evaluate a statement
refuses rather than pretending, so an escape hatch cannot silently become a way
to forget the scope.

## 12. Documentation is part of the contract

Every adopter example compiles, or it says in writing that it does not. The
corpus is declared in code rather than discovered by a glob, so a document is
either inside the tested surface or deliberately outside it; there is no silent
third state. An unclassified code fence is a refusal for the same reason.

## 13. Evidence, not assertion

A claim that a gate passed is worth what it costs to re-derive. Reports state a
verdict in a closed vocabulary, the bundler binds that verdict to the report's
digest, the gate definition's digest and the run identity, and a lane that did
not run produces no evidence rather than an assumed green. A register row whose
status is not backed by a bound record is a row that waits.

---

## 14. Identifier namespaces: gates, findings, diagnostics

Three namespaces share this tree, and they are structurally disjoint. Confusing
them is not a style problem — it makes a pool guard read as the closure of a
build-isolation gate.

### 14.1 Acceptance gates — `PREFIX-NNN`

An acceptance gate's ID is 2–6 ASCII uppercase letters, a single hyphen, and
exactly three digits. It is a row of the acceptance register, it blocks a build,
and its prefix comes from a closed set (the register's namespace table records
the same set). The grammar cannot match a snake_case test name, so a legacy
`dev_01` proof can never be *parsed* as a gate ID.

### 14.2 Audit findings — `MNC-###`, `DG-###`, `KFA-###`, `EGHIL-###`

A finding names something an audit observed and someone fixed, or has not fixed
yet. It is not a row the build blocks on, and `cargo xtask gates` does not require
it to resolve in the register. The `MNC-` family is the security and tenancy
findings; `EGHIL-` remains, at the time of writing, a dangling family — see
`conformance/README.md` for the record.

### 14.3 Analyzer diagnostics — the published families

An analyzer diagnostic is what `eghil check` and `cargo xtask dep-rules` print
for a workspace member. Its families are:

| Family | Concern |
| --- | --- |
| `AUTH` | authority, authorization and plane violations |
| `CONC` | concurrency posture — locking, idempotency, retry |
| `DEP` | dependency and layering violations |
| `DELTA` | delta-ledger and stream declarations |
| `MOD` | module manifest and graph shape |
| `MIG` | migration immutability and expand-contract |
| `SCOPE` | scope and tenancy declarations |

None of these families is a declared gate prefix, and that is deliberate: the two
namespaces must not share a string. Where an identifier once wore both shapes it
was re-pointed rather than duplicated — `ARCH-001`, the "a controller directly
accesses persistence" diagnostic, is now `DEP-001`, by ADR 0023's third decision.
The old `SEC-`-prefixed *findings* moved to the live findings that describe them;
`SEC-` remains a live *gate* prefix.

### 14.4 The published `eghil check` sample

The diagnostic namespace is published here, in a code block, because that is
where the boundary is policed: prose may legitimately cite a gate ID — that is
the point of having a register — but a diagnostic printed in a code block may
never wear a gate prefix. The sample below is the diagnostic vocabulary, and it
contains no gate-shaped token at all.

```text
DEP-001 controller directly accesses persistence; the controller must reach it through the module's store port
DEP-002 foundation module declares a dependency on a layer above it
AUTH-011 tenant-plane execution resolved authority without a verified host context
AUTH-012 a request-supplied tenant id was treated as authority
CONC-004 mutation profile declares no idempotency contract
CONC-005 pessimistic lock declared outside a transaction boundary
DELTA-001 event appended without a delta declaration
MOD-002 module manifest declares an operation with no capability
MIG-003 an applied migration was rewritten instead of superseded
SCOPE-005 query reaches a tenant-scoped table without a tenant scope
```

Each line is a diagnostic code followed by the condition it reports. The
analyzer's own tests assert that a diagnostic family can never be re-registered
as a gate prefix, and that a code block in this section can never print one.

## 15. What the namespace boundary refuses

A re-collision, not a first collision. The gate refuses:

- a diagnostic family that is also a declared gate prefix;
- a gate-shaped token inside a code block of this document whose prefix is a
  declared gate prefix;
- a finding namespace added to the declared gate prefix set;
- an acceptance row whose ID is not `PREFIX-NNN`, or whose prefix is undeclared.

It does **not** refuse a gate ID written in prose, and it does not refuse a
longer spec identifier that merely contains one. The boundary is about the
namespace a printed diagnostic lives in, not about mentioning a gate.

## 16. Status of this document

This specification is normative about the namespaces it publishes and descriptive
about everything else. It has not been validated by a run on this candidate: the
analyzer, the register gate and the dependency gate have not been executed here,
and no section above should be read as reporting a green result.

Where this document and a source file disagree, the source wins and this document
is the thing that needs fixing. That ordering is intentional: a specification
that outranks the code is a specification nobody re-reads.
