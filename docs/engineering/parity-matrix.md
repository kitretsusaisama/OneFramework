---
doc_id: KELSON-GOV-031
title: Competitive Feature Parity and Differentiation Matrix
document_type: governance
domain: governance

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - executive
  - engineering
  - product

classification: internal

created: 2026-12-09
updated: 2026-12-09

source_commit: ee2410b

related_adrs: []
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence:
  - docs/engineering/audit-summary.json
  - docs/engineering/feature-status.csv
  - docs/engineering/research/competitive-js.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: quarterly
---

# Competitive Feature Parity and Differentiation Matrix

What KELSON has, measured against what established frameworks provide, with
every claim traceable to either a measurement in this repository or a named
external source.

## 1. Evidence discipline for this document

| Evidence class | How it is marked |
|---|---|
| Measured in this repository | figure + path to the generated artifact |
| Competitor capability | named, with the caveat that it is from vendor documentation |
| KELSON capability status | the directive's 8-status vocabulary |
| Unverified | **`UNVERIFIED`** in bold, always |

**A constraint on this document, stated up front.** Web search and fetch were
unavailable while it was written (the search endpoint returned an
authentication failure). Therefore competitor capabilities are stated from
general knowledge of these frameworks and are **`UNVERIFIED`** unless a source
appears in `docs/engineering/research/`. They must be re-checked against
primary documentation before any external claim is published.

## 2. KELSON's measured position

From [`audit-summary.json`](../engineering/audit-summary.json):

| Measure | Value |
|---|---:|
| Packages | 90 (79 in root workspace, 11 outside) |
| Rust lines | 421,367 |
| Test functions | 3,981 |
| Capabilities at `IMPLEMENTED_UNVERIFIED` | 47 of 47 |
| Capabilities at `IMPLEMENTED_VERIFIED` | **0** |
| Releases produced | **0** |
| Databases qualified | **0 of 2** |
| Recorded performance benchmarks | **0** |

The distance between "47 capabilities implemented" and "0 verified" is the
entire product problem in one row.

## 3. Feature parity matrix

KELSON status values are measured (`feature-status.csv`). Competitor values are
vendor-documented and `UNVERIFIED` here.

| Capability | KELSON status | Laravel | Symfony | Django | Spring Boot | NestJS |
|---|---|---|---|---|---|---|
| HTTP routing | `IMPLEMENTED_UNVERIFIED` | yes | yes | yes | yes | yes |
| Middleware | `IMPLEMENTED_UNVERIFIED` | yes | yes | yes | yes | yes |
| ORM / models | `IMPLEMENTED_UNVERIFIED` | Eloquent | Doctrine | Django ORM | JPA/Hibernate | TypeORM/Prisma |
| Query builder | `IMPLEMENTED_UNVERIFIED` | yes | DQL | yes | Criteria | yes |
| Migrations | `IMPLEMENTED_UNVERIFIED` | yes | yes | yes | Flyway/Liquibase | yes |
| Validation | `IMPLEMENTED_UNVERIFIED` | yes | yes | forms | Bean Validation | class-validator |
| Sessions | `IMPLEMENTED_UNVERIFIED` | yes | yes | yes | yes | yes |
| CSRF | `IMPLEMENTED_UNVERIFIED` | yes | yes | yes | yes | partial |
| Auth (first-party) | `IMPLEMENTED_UNVERIFIED` | Breeze/Fortify | Security | built-in | Security | Passport |
| Authorization policies | `IMPLEMENTED_UNVERIFIED` | Gates/Policies | Voters | permissions | `@PreAuthorize` | Guards |
| Queues | `IMPLEMENTED_UNVERIFIED` | Horizon | Messenger | Celery (3rd) | `@Async`/Batch | BullMQ |
| Scheduling | `IMPLEMENTED_UNVERIFIED` | yes | yes | 3rd | `@Scheduled` | `@Cron` |
| Events | `IMPLEMENTED_UNVERIFIED` | yes | EventDispatcher | signals | ApplicationEvent | EventEmitter |
| Cache | `IMPLEMENTED_UNVERIFIED` | yes | yes | yes | yes | yes |
| Storage | `IMPLEMENTED_UNVERIFIED` | Filesystem | Flysystem | Storage | Resource | multer |
| Template engine | `IMPLEMENTED_UNVERIFIED` | Blade | Twig | DTL | Thymeleaf | — |
| CLI generators | `IMPLEMENTED_UNVERIFIED` (unexecuted) | Artisan | Console | manage.py | — | Nest CLI |
| Dependency injection | **`MISSING`** | container | container | — | container | container |
| Multi-tenancy (first-party) | `IMPLEMENTED_UNVERIFIED` | 3rd-party | — | 3rd | — | — |
| Audit trail | `IMPLEMENTED_UNVERIFIED` | 3rd | — | — | — | — |
| Observability | `IMPLEMENTED_UNVERIFIED` | Telescope | Profiler | — | Actuator/Micrometer | — |
| WASM extensions | `IMPLEMENTED_UNVERIFIED` | — | — | — | — | — |
| Runtime generations | `IMPLEMENTED_UNVERIFIED` | Octane (partial) | — | — | — | — |
| Package registry | **`MISSING`** | Packagist | Packagist | PyPI | Maven | npm |
| Release pipeline executed | **`MISSING`** | yes | yes | yes | yes | yes |
| Stable public API | **`MISSING`** | yes | yes | yes | yes | yes |

### The three `MISSING` rows that matter most

1. **Dependency injection.** Every competitor has a service container; KELSON
   has none. Verified: no `keel-di`/`keel-inject`/`keel-container` exists, and
   `keel-composition` is an extension-manifest resolver, not a container.
2. **Package registry.** A framework without a way for third parties to publish
   extensions cannot grow an ecosystem.
3. **Release pipeline executed.** Every competitor ships regularly. KELSON has
   never produced a release.

## 4. Where KELSON can genuinely differentiate

These are capabilities with no first-party equivalent in the named competitors.
Each is `IMPLEMENTED_UNVERIFIED` — the code exists, nothing is proven.

| Capability | Why it is a real differentiator | What would prove it |
|---|---|---|
| **Runtime generations** | Zero-downtime activation with request pinning and a drain ceiling. Octane is a partial analogue. 13,903 lines, 125 tests. | `RUN-001`…`RUN-006` passing under fault injection |
| **Transactional outbox + inbox** | Exactly-once *effects* via a durable outbox, not just at-least-once delivery. Laravel has no first-party equivalent. | Kill-between-commit-and-publish test with replay |
| **WASM extension modules** | Sandboxed third-party code with a manifest drift guard. No competitor offers this. | A hostile guest cannot escape; resource limits enforced |
| **Supply-chain integrity** | Ed25519 attestation, SBOM digest derived from shipped bytes, signature envelope. | A first signed release that the installer verifies |
| **First-party multi-tenancy** | RLS plus application scope, not a third-party package. | Adversarial cross-tenant test on **both** engines |
| **Template linting** | Static analysis of templates. No competitor ships this. | Linting finds a real defect in a fixture |
| **Compile-time safety** | Rust's type system makes whole error classes unrepresentable. | Comparative defect-density study — **`NOT_RUN`** |

The differentiation is real *in design*. It becomes real *in product* only when
the fourth column passes.

## 5. Where KELSON is structurally behind

These are not implementation gaps; they are consequences of the platform choice.

| Area | KELSON | Competitors | Why |
|---|---|---|---|
| Compile time | Unmeasured | Laravel: instant; Django: instant | Rust monomorphisation and codegen. **`UNVERIFIED`** — no benchmark exists |
| Binary size | Unmeasured | N/A (interpreted) | Rust links a runtime |
| Ecosystem | 0 packages | Packagist: 30k+ | **`UNVERIFIED`** count, but the gap is structural |
| Hiring pool | Small | Large | Rust developers are scarcer than PHP/Python/Java |
| Learning curve | High | Moderate | Ownership, lifetimes, async |
| Iteration speed | Slow (recompile) | Fast (interpreted) | The `kelson dev` hot-reload story must compensate — today it is a stub |

The honest framing: KELSON trades iteration speed and ecosystem size for
memory safety, predictable performance and compile-time correctness. That trade
is defensible for some products and wrong for others. A framework that pretends
otherwise is lying to its users.

## 6. What must be true before KELSON claims parity

| # | Claim | Evidence required | Current |
|---|---|---|---|
| 1 | A developer can create and run an app | `kelson new` produces a compiling app that serves `GET /` | `FAILED` — writes 2 config files |
| 2 | Tests pass | `cargo test --workspace --all-features`, 0 failures | 85 failures |
| 3 | A database works | PostgreSQL qualified from empty | `NOT_RUN` |
| 4 | A second database works | MySQL qualified independently | `NOT_RUN` |
| 5 | A release exists | Signed artifact, installer verifies | `NOT_RUN` |
| 6 | Upgrades work | vN → vN+1 fixture passes | `NOT_RUN` |
| 7 | Performance is measured | Published benchmark methodology and results | `NOT_RUN` |

**No external parity claim is supportable until rows 1–3 pass.** They are listed
in dependency order: you cannot measure a framework you cannot run.

## 7. The strategic read

KELSON's feature breadth is genuinely competitive — 47 capabilities implemented
across an ORM, HTTP layer, template engine, queue system, tenancy and WASM
runtime. Seven capabilities have no first-party competitor equivalent.

The gap is not features. It is:

1. **On-ramp**: `kelson new` produces nothing runnable. This is the single
   highest-value fix in the programme.
2. **Verification**: zero capabilities verified, zero databases qualified.
3. **Distribution**: zero releases.
4. **Ecosystem**: no registry, no dependency injection for plugin composition.

Items 1 and 2 are engineering work with a known shape. Items 3 and 4 are
programme work requiring owners.

## 8. Reproduction

```bash
python tools/audit/repo_audit.py     # feature statuses and inventory
python tools/audit/arch_audit.py     # package generations
python tools/audit/metrics.py        # this document's KELSON figures
```

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-09 | 1.0.0 | KELSON figures measured; competitor cells vendor-documented and unverified |
