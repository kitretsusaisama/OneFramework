---
doc_id: EGHIL-PROJ-003
title: Glossary
document_type: executive
domain: project

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - operations
  - product
  - auditor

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

# Glossary

The vocabulary this documentation set uses, and the words it refuses to use
loosely. Every definition is either taken from the code that implements the
concept or from a governance document in this tree.

## 1. Project and crate names

| Term | Meaning |
|---|---|
| **EGHIL** | The project. Used as the prefix for document identifiers (`EGHIL-ARCH-001`). |
| **EGHIL** | The Rust crate namespace: `eghil-*` packages. |
| **`eghil`** | The published facade crate at `framework/eghil` — the one dependency an application names. |
| **OneFramework** | The repository name (`github.com/kitretsusaisama/OneFramework`); the same codebase. |
| **`eghil`** | The fused distribution package produced by `cargo xtask fuse` into `target/fuse/eghil`, and the CLI binary from `tooling/eghil-cli`. |

The `eghil`/`eghil` split is real and ongoing: `ADR-0022` (missing) is cited by
27 files about package naming. Use the exact checked-in name; do not invent
aliases.

## 2. Structural terms

| Term | Meaning |
|---|---|
| **Workspace member** | A Cargo package listed in `Cargo.toml` `[workspace].members`. Currently 79. |
| **Topology class** | The architectural category a package declares in `deps-policy.toml` (`foundation`, `execution`, `application`, `services`, `tools`, `framework`, …). The class matrix refuses illegal cross-class edges. |
| **Facade** | A package that re-exports another's surface without reimplementing it. `framework/eghil` is the facade. |
| **Umbrella** | One of the nine `crates/*` integration packages that group finer-grained packages. |
| **Kernel** | `crates/kernel` / `platform/eghil-core`. Types, context, errors, lifecycle primitives. Async-free by decision (`ADR-0051`). |
| **Engine** | `platform/eghil-engine`. Executes commands, queries and transactions. |
| **Host** | `platform/eghil-application-host`. The public boot path over `eghil-lifecycle` (`ADR-0031`). |

## 3. Runtime terms

| Term | Meaning |
|---|---|
| **Generation** | An immutable, validated runtime plan a serving process executes. Activations swap generations; in-flight requests stay pinned to the generation they started on. |
| **Activation** | The act of making a candidate generation authoritative. Coordinated by `platform/eghil-runtime-control` (`ADR-0047`). |
| **Data plane** | The serving path that executes a generation. |
| **Control plane** | The authority that validates and activates candidates. Must not mutate data-plane state through undocumented imports (`ARCHITECTURE_CONSTITUTION.md` A-04). |
| **Drain** | Graceful shutdown: stop admitting, finish accepted work, then close. A drain ceiling cuts a stalled handler at the socket. |
| **Fencing** | Preventing a stale authority from acting — e.g. an old lease holder whose epoch has been superseded. |
| **Lease** | A time-bounded grant to act. Renewed; expired leases are reclaimable. |
| **Idempotency** | A retried operation produces the same observable result once. Not the same as "safe to retry" unless stated. |
| **Outbox / Inbox** | Durable messaging patterns: write to an outbox in the same transaction as the state change; deliver from it; record receipt in an inbox to suppress duplicates. |
| **Saga** | A long-running workflow where each step has a compensating action. |
| **Compensation** | The undo action for a completed saga step. |

## 4. Security terms

| Term | Meaning |
|---|---|
| **Principal** | The authenticated actor a request acts as. |
| **Tenant** | An isolation boundary. A request carries tenant scope; a read without one must refuse rather than match every row (`claims.toml:no-cross-tenant-tautology`). |
| **Scope** | The resource boundary a grant applies within. |
| **Elevation** | A time-bounded, dual-controlled grant of higher authority. |
| **RLS** | Row-Level Security. PostgreSQL policies enforced by the database; MySQL uses tenant schema/principal routing instead. The two are **not** proven equivalent. |
| **Trust boundary** | A line across which data or authority must be validated. Register at `docs/security/trust-boundaries.md`. |
| **TCB** | Trusted Computing Base — the part that must be correct for the security claim to hold. |

## 5. Extension terms

| Term | Meaning |
|---|---|
| **Module** | A WASM artifact that supplies handlers across the ABI seam. Indexed in `packages.toml`. Currently six: `marker`, `appointments`, `oauth2`, `echo`, `counter`, `orders`. |
| **Sidecar manifest** | The reviewed `module.toml` a guest's `guest_entry!` manifest must normalise to, or the load is refused with `WasmError::Drift`. |
| **ABI seam** | The versioned interface between host and guest. Changes are compatibility events. |

## 6. Documentation and evidence terms

Defined fully in `docs/governance/evidence-vocabulary.md` and
`docs/governance/engineering-maturity.md`. Summarised:

| Term | One-line meaning |
|---|---|
| `SOURCE_PRESENT` | The file exists. Nothing more. |
| `STATIC_PASS` / `UNIT_PASS` / `INTEGRATION_PASS` | A named check passed on a named commit. |
| `QUALIFIED` | Met stated acceptance criteria under stated conditions, with a record. |
| `PRODUCTION_APPROVED` | A named human accepted it. |
| `NOT_RUN` | The check exists and was not executed here. |
| `BLOCKED` | It cannot be executed (no service, environment or authority). |
| `DRAFT` … `ARCHIVED` | **Document** lifecycle. Unrelated to the above. |

## 7. Words this documentation does not use loosely

| Avoid | Because | Use instead |
|---|---|---|
| "works" | Unfalsifiable | `UNIT_PASS` at `<commit>`, or `SOURCE_PRESENT` |
| "production-ready" | Implies approval nobody gave | `PRODUCTION_APPROVED` by `<name>` on `<date>`, or nothing |
| "supported" | Ambiguous between "implemented" and "we will fix bugs in it" | State which, separately |
| "secure" | A property, not an adjective | Name the control and its verification |
| "complete" | Almost never true of a subsystem | Name what is covered and what is not |
| "should work" | A guess presented as a design | `PROPOSED`, or `NOT_RUN` |

## 8. Milestone vocabulary

`KF00`–`KF23` are engineering milestones, recorded in `docs/engineering/` and
`docs/handbook/18-engineering-milestones.md`. `P0`/`P1` are refactor
programmes under `docs/refactor/`; `RF01`–`RF18` are its workstreams; `R0`–`R8`
are its execution phases.

A milestone name is a label for a body of work, not a status. `KF23` being
"the current milestone" says nothing about whether its acceptance criteria were
met — several were not.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Initial glossary at commit `7bf91e3` |
