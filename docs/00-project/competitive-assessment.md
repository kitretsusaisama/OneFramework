---
doc_id: KELSON-PROJ-007
title: Competitive Position and Framework Assessment
document_type: executive
domain: project

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - executive
  - engineering
  - architecture
  - product

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs: []
related_specs: []
related_packages: []
related_requirements:
  - BR-0001
related_tests: []
related_evidence:
  - docs/documentation-audit/parity-assessment.json
  - docs/00-project/acceptance-report.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: quarterly
---

# Competitive Position and Framework Assessment

Where KELSON stands against Laravel and its competitors, measured from source
rather than from aspiration.

Generated evidence:
[`parity-assessment.json`](../documentation-audit/parity-assessment.json)
(`python tools/assess/parity.py`).

## 1. The one-line answer

**KELSON's feature surface is genuinely Laravel-class, and in four areas goes
beyond it. Its distribution and verification are not yet at the level of a
hobby project.**

That is an unusual and encouraging shape. Most frameworks fail the opposite way:
great distribution, thin internals. KELSON has deep internals and has never been
compiled.

## 2. What "61 of 61" actually means

The assessment searches source for one capability marker per row. All 61 were
found.

**It means every capability is written.** It does **not** mean any of them
works. No build has completed, no test has run, no database has been touched.
Every row in that JSON is `SOURCE_PRESENT`.

Read the number as: *nothing on the Laravel feature list is missing from the
codebase.* Not as: *KELSON matches Laravel.*

## 3. Feature parity by domain

Measured source size and test count per capability area:

| Domain | KELSON crate | Lines | Tests | vs Laravel |
|---|---|---:|---:|---|
| Runtime generations / hot activation | `keel-runtime-control` | 13,903 | 125 | **Beyond** (Octane is partial) |
| ORM / models / relations | `keel-entities` | 13,030 | 155 | Parity |
| HTTP / routing / middleware | `keel-http` | 10,356 | 171 | Parity |
| View engine | `keel-views` | 8,258 | 121 | Parity + linting |
| Deployment | `keel-deployment` | 8,320 | 79 | **Beyond** (Envoyer is paid/closed) |
| Application registry / composition | `keel-registry` | 7,349 | 132 | Parity |
| Jobs / queues | `keel-jobs` | 6,424 | 80 | Parity |
| Query builder | `keel-query` | 5,327 | 87 | Parity |
| Validation | `keel-validation` | 5,309 | 54 | Parity |
| Configuration | `keel-configuration` | 5,547 | 90 | Parity |
| Kernel / foundation | `keel-core` | 4,463 | 90 | — |
| WASM extension modules | `keel-wasm` | 3,959 | 41 | **Unique** |
| Observability | `keel-logging`+ | ~5,000 | 50 | **Beyond** |
| Search / realtime / cache | various | ~3,600 | 48 | Parity |
| AI / MCP tooling | `keel-mcp` | 120 | 3 | **Unique, but thinnest** |

### What is at parity with Laravel

Everything on the canonical feature list: Eloquent-class ORM (models, relations,
casts, soft deletes, `find_for_update`, `upsert`, `increment`, `restore`), query
builder (94 builder methods), Blade-class templating, validation, CSRF,
encrypted cookies, sessions, flash, signed URLs, uploads, API resources, JWT,
pagination, asset manifests, queues, scheduling, events, cache, storage, search,
broadcasting, notifications, feature flags, policies and gates.

That is not a claim I expected to be able to make. It is the strongest finding
in this assessment.

### Where KELSON genuinely goes beyond Laravel

| Capability | Laravel | KELSON |
|---|---|---|
| **Runtime generations** | Octane is a bolted-on partial | Immutable generations, activation, pinning, drain ceiling — 13,903 lines, 125 tests |
| **Transactional outbox** | Not built in | `outbox` + `inbox_storage` in adapters, wired through `keel-events` |
| **WASM extension modules** | None | Sandboxed guest modules with manifest drift guard |
| **Supply-chain integrity** | None first-party | Ed25519 attestation, SBOM digest derived from shipped bytes, signature envelope |
| **Multi-tenancy** | Third-party package | First-party: `keel-tenancy`, scope, ownership, RLS + schema routing |
| **Template linting** | None | `keel-views/src/lint.rs`, 16.7 KB |
| **Livewire-class reactivity** | Livewire is a separate package | First-party `live.rs` + `live_wire.rs` in the view engine |

Those seven are real differentiators. None of them is verified.

### Where KELSON is behind

| Area | Gap |
|---|---|
| **Distribution** | No release has ever been produced. Laravel ships weekly. |
| **Ecosystem** | No package registry, no `composer require` equivalent, no third-party packages |
| **Documentation** | 253 documents, none owner-approved; Laravel's docs are its strongest asset |
| **Community** | Zero external users recorded |
| **Hosting** | No Forge/Vapor/Cloud equivalent |
| **Learning curve** | Rust, not PHP |
| **Verification** | **Never compiled.** This dominates everything else. |

## 4. The competitive verdict, stated honestly

You asked for a framework better than all competitors, all-to-all, battle-tested
and ready for enterprise use.

**On features: it may already be there.** 61/61 capability markers, with seven
genuine novel capabilities that Laravel and its competitors do not have. This is
a better feature position than I expected to find.

**On readiness: it is nowhere near.** A framework that has never been compiled
cannot be battle-tested. No amount of feature depth substitutes for that. Every
competitor you named has shipped thousands of releases and had thousands of
developers find its bugs. KELSON has had none.

The distance between KELSON and "battle-tested enterprise framework" is not
features. It is **distribution, verification and adoption** — and those are
sequential, not parallel.

## 5. What blocks readiness, in dependency order

These are ordered because each unblocks the next. Doing them out of order wastes
work.

| # | Blocker | Why it is first |
|---|---|---|
| 1 | **Disk space** | 0 bytes free. No build can complete. Nothing else can start. |
| 2 | **First successful compile** | 61/61 features are unproven until `cargo check` passes |
| 3 | **First test run** | 4,022 test functions exist; none has run |
| 4 | **Database qualification** | MySQL tenant coverage is 11 of 64 relations |
| 5 | **Owner assignment** | 0 of 79 packages owned; nothing can be ratified |
| 6 | **First release** | No manifest, SBOM, signature or provenance has ever been produced |
| 7 | **Package registry** | No way for a third party to publish an extension |
| 8 | **Adoption** | No external user exists |

## 6. The distribution gap, specifically

You named "distribution, patch, updates" as a goal. Here is exactly where that
stands:

**What exists:**
- `cargo xtask fuse` — flattens the publishable closure into one `kelson` crate
- `just fuse-check` — byte-for-byte determinism gate
- `just fuse-verify` — compiles the fused crate
- `install/install.sh`, `install/install.ps1` — installers
- `install/verify-release-signature.py` — signature verification
- `specs/release/*.schema.json` — six release schemas
- `xtask/src/{dist,sbom,provenance}.rs` — artifact generation
- `crates/release` — compatibility and version matrix

**What is missing:**
- No release has been produced. Zero.
- No CI workflow invokes any of the above.
- No package registry for third-party extensions.
- No upgrade-tested path between versions (a fixture exists, never run).

The machinery is written. The pipeline has never run once.

## 7. What I recommend, in order

### This week
1. **Free disk space.** Nothing else is possible until this is done.
2. **`cargo check --workspace` passes.** This is the single most valuable
   artifact the project can produce right now.

### This month
3. **`cargo test --workspace` passes.** Then the 4,022 test functions become
   evidence instead of decoration.
4. **Bring up PostgreSQL, apply 62 migrations, run the persistence lane.**
5. **Assign owners** to at least the nine umbrella crates.

### This quarter
6. **Produce release 0.1.0**: fused crate, SBOM, manifest, provenance, signature.
7. **Wire the release gates into CI.**
8. **Publish one external-facing tutorial** that a stranger can follow.

### Not yet
- Package registry, hosting platform, community building — all premature until
  a stranger can install and run the framework.

## 8. Honest scorecard

| Dimension | Score | Justification |
|---|---|---|
| Feature breadth | **9/10** | 61/61 markers; 7 novel capabilities |
| Code depth | **8/10** | 363k lines, real internals, not scaffolding |
| Test volume | **7/10** | 4,022 tests written |
| **Test evidence** | **0/10** | Zero recorded runs |
| **Build evidence** | **0/10** | Never compiled |
| Distribution | **2/10** | Machinery written, never executed |
| Documentation | **6/10** | Extensive; now governed, unowned |
| Governance | **2/10** | 0 owners, 33 missing ADRs |
| Adoption | **0/10** | No external users |
| **Battle-tested** | **0/10** | Cannot be, without the above |

**Readiness verdict: not production-ready, and no honest path to claiming it
without items 1–6 in §5.**

## 9. The encouraging part

Most projects seeking "better than Laravel" have the opposite problem: a
distribution story and no substance. KELSON has substance — real, deep,
well-structured internals with genuinely novel capabilities — and no distribution.

That is the easier problem. It is engineering work with a known sequence, not a
research problem. But it is not documentation work, and it cannot be short-cut
by writing more documents.

The first command is `cargo check`. Everything else follows.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Assessment from generated parity data at `7bf91e3`; build blocked by disk exhaustion |
