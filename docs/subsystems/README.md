---
doc_id: KELSON-SUB-001
title: Subsystem Documentation Contract
document_type: subsystem
domain: subsystem

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - security
  - quality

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

# Subsystem Documentation Contract

Every KELSON subsystem specification answers the same 40 questions. Not every
page needs 40 headings — a small subsystem answers several in one paragraph —
but **no page may omit security, failure behaviour or evidence** where they
apply.

This contract exists because a subsystem that is documented only in its happy
path is documented for the person who wrote it, not for the person who will be
paged at 03:00.

## 1. The contract

The `docs/templates/subsystem-specification.md` template carries these sections.
Each row states what the section must contain to be useful.

| # | Section | Must contain |
|---|---|---|
| 1 | Executive summary | What it does, in five sentences, for a reader who will stop here |
| 2 | Purpose | The problem it solves |
| 3 | Scope | What is inside the boundary |
| 4 | Non-goals | What is **deliberately** outside — as important as scope |
| 5 | Terminology | Domain words, defined once |
| 6 | Requirements | Stable ids; link to `docs/registry/requirements.json` |
| 7 | Architecture | Where it sits, what it talks to |
| 8 | Component model | The units and their responsibilities |
| 9 | Dependency model | What it may depend on; what may depend on it |
| 10 | Public interfaces | Signatures that consumers may rely on |
| 11 | Internal interfaces | Seams that may move without notice |
| 12 | Type definitions | Key types and their invariants |
| 13 | Data structures | Persistence and in-memory shapes |
| 14 | State machines | States, transitions, and what triggers each |
| 15 | Lifecycle | Init, start, drain, stop, dispose |
| 16 | Runtime execution | What actually happens on a request |
| 17 | Integration contracts | Wire formats, protocol versions |
| 18 | Configuration | Every key, its type, default, and failure mode |
| 19 | Feature gates | Cargo features and their effect |
| 20 | Security | Trust boundary, controls, what it trusts |
| 21 | Threat model | Adversary and attack surface, or a link to one |
| 22 | Concurrency | Shared state, ordering, races |
| 23 | Error handling | Taxonomy and what each error means to a caller |
| 24 | Retry behaviour | What is safe to retry and what is not idempotent |
| 25 | Failure modes | What breaks, how it looks, how it is noticed |
| 26 | Recovery | What an operator does |
| 27 | Performance | Known envelope and how it was measured (or `NOT_RUN`) |
| 28 | Resource budgets | Memory, connections, queue depth, timeouts |
| 29 | Observability | Logs, metrics, traces, and what is **not** emitted |
| 30 | Testing | What is tested and at which level |
| 31 | Conformance | Which suite proves it, per adapter where applicable |
| 32 | Deployment | What an operator must provide |
| 33 | Operations | Link to the runbook |
| 34 | Compatibility | What may change and when |
| 35 | Known limitations | Stated plainly |
| 36 | Open risks | With severity and owner |
| 37 | Implementation references | Real paths |
| 38 | Acceptance criteria | Objective and checkable |
| 39 | Related decisions | ADR ids, even when the document is missing |
| 40 | Revision history | Dated table |

## 2. The three non-negotiables

### 2.1 Implementation status is declared

Every page carries an `implementation_status` from
`docs/governance/engineering-maturity.md`. `SOURCE_PRESENT` is the default and
is the correct answer for most of this tree: the code is there and nothing has
been run.

### 2.2 Failure behaviour is written down

Sections 22–26 are not optional. A subsystem page that does not say what happens
when the database is unreachable, when a lease expires mid-operation, or when
the process is killed between two writes has not described the subsystem.

### 2.3 Evidence is cited or its absence is stated

Section 37 names real paths. If a claim cannot be traced to a path, it does not
go in the page.

## 3. Subsystem inventory

The domains the target architecture requires. Pages marked **authored** exist in
this increment; the rest are recorded in
`docs/documentation-audit/documentation-gap-register.csv` with an objective
acceptance criterion rather than a placeholder file.

| Subsystem | Status | Page |
|---|---|---|
| Kernel and foundation | authored | [`kernel-and-foundation.md`](kernel-and-foundation.md) |
| Application lifecycle and host | authored | [`application-lifecycle.md`](application-lifecycle.md) |
| Configuration | authored | [`configuration.md`](configuration.md) |
| Identity, authorization, tenancy | authored | [`identity-and-tenancy.md`](identity-and-tenancy.md) |
| Durable execution: jobs, events, workflows | authored | [`durable-execution.md`](durable-execution.md) |
| Database and adapters | authored | [`data-and-adapters.md`](data-and-adapters.md) |
| WASM modules and extension | authored | [`wasm-modules.md`](wasm-modules.md) |
| Runtime control plane | authored | [`runtime-control.md`](runtime-control.md) |
| HTTP, routing, views | gap | not yet authored |
| Validation | gap | not yet authored |
| Cache, storage, search, realtime | gap | not yet authored |
| Notifications | gap | not yet authored |
| Observability, audit | gap | not yet authored |
| AI, agents, MCP | gap | not yet authored |
| Build and release | gap | see `docs/build-release/` |

## 4. How to write one

1. Copy `docs/templates/subsystem-specification.md`.
2. Read the actual source before writing a sentence. `Cargo.toml` first, then
   the crate root, then the module you are describing.
3. Fill in `implementation_status` honestly. If nothing was run, `SOURCE_PRESENT`.
4. Remove every `{{PLACEHOLDER}}` — `validate_metadata.py` refuses an
   `APPROVED` or `PUBLISHED` document that still contains one.
5. Run `python tools/docs/validate_metadata.py --path docs/subsystems`.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Contract defined at commit `7bf91e3` |
