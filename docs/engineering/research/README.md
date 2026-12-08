---
doc_id: KELSON-GOV-032
title: "Competitive Research: Composition Models and Framework Gaps"
document_type: governance
domain: governance

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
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
  - docs/engineering/research/competitive-js.md
  - docs/engineering/parity-matrix.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Competitive Research: Composition Models and Framework Gaps

A synthesis of what is established, what is not, and what KELSON must decide.

## 1. Scope and an honest limit

Five research agents were commissioned across the PHP, JavaScript/TypeScript,
Python, Java, Rust and distribution ecosystems. **Only one deliverable
survived**: [`competitive-js.md`](competitive-js.md), 779 lines with 47
fetched sources and 30 explicit `UNVERIFIED` markers.

The other four agents completed without writing their files, and the web-search
endpoint returned an authentication failure during this session, so I could not
re-do their work myself.

**Consequence, stated plainly:**

| Ecosystem | Research status |
|---|---|
| JavaScript / TypeScript | **Delivered**, sourced, 5 frameworks |
| PHP (Laravel, Symfony, CakePHP, CodeIgniter) | **`BLOCKED`** â€” no search endpoint |
| Python / Java | **`BLOCKED`** â€” no search endpoint |
| Rust (Axum, Actix, Loco, â€¦) | **`BLOCKED`** â€” no search endpoint |
| Distribution / release engineering | **`BLOCKED`** â€” no search endpoint |

I will not write those documents from memory and present them as research.
That would be exactly the bluff this programme forbids. They are recorded as
`BLOCKED` with the reason, and they need a working search endpoint or a human
researcher to close.

What follows is what the delivered research and this repository's own
measurements actually establish.

## 2. The composition finding â€” the most decision-relevant result

The JS research separates five frameworks into three composition models and
documents the cost of each. This bears directly on KELSON's missing DI.

### Model A â€” runtime container with reflection (NestJS, AdonisJS)

The container resolves at runtime from `design:paramtypes` metadata emitted by
`emitDecoratorMetadata`. The vendors document the costs themselves:

- **Interfaces cannot be tokens.** *"TypeScript types and interfaces are erased
  during compilation, so Nest can't reference them at runtime."* The workaround
  is `Symbol` tokens plus `@Inject(SYMBOL)`, or an abstract class that survives
  as both contract and token. A language-level limitation leaks into the
  framework's core API.
- **Generics and interfaces cannot be validated** for the same erasure reason.
- **The graph exists only in memory**, so a dependency cycle is a *runtime*
  failure (`forwardRef()` exists to paper over it) and a missing provider is a
  boot-time failure rather than a compile error.
- **Resolution is repeated**, which is why AdonisJS shipped "faster container
  resolution" and Nest documents sub-tree identity as a gotcha.

### What this means for Rust

Every one of those costs is a consequence of **type erasure** â€” a problem Rust
does not have. A Rust framework that copied a runtime container would:

- pay runtime resolution cost for a compile-time-decidable graph,
- turn compile errors into boot errors,
- and require `Arc<dyn Trait>` everywhere, defeating monomorphisation.

**The only costs Model A solves that Rust does not already solve are dynamic
loading and plugin discovery** â€” and those are exactly the boundaries where a
runtime container is justified.

**Recommendation, recorded as a decision to ratify:** KELSON composes
applications at compile time through constructor parameters. Where dynamic
plugin resolution is genuinely needed (WASM modules, third-party extensions),
scope a container to that boundary only. Do not expose a general-purpose
runtime service locator.

This resolves `docs/research/README.md` Â§5's open question about research
section "8.1 Dependency injection" â€” there is no DI crate because the decision
was never recorded, not because the work was missed.

## 3. What the JS ecosystem confirms about KELSON's gaps

From the delivered research, three findings transfer beyond JavaScript:

1. **Convention over configuration wins onboarding.** Every framework studied
   ships a project generator that produces a working application in one
   command. KELSON's `kelson new` produces two configuration files and no
   source. This is the on-ramp gap recorded in
   [`17-developer-journey-audit.md`](../17-developer-journey-audit.md).

2. **Type-safety at boundaries is table stakes.** Zod, tRPC and class-validator
   exist because untyped JSON at an API boundary is a defect generator. Rust
   already provides this via serde and the type system â€” which means KELSON can
   claim an advantage *if it demonstrates it*, and cannot claim it merely by
   existing.

3. **Package registries define ecosystems.** npm's reach is why the JS
   ecosystem is large. KELSON has no registry, recorded as `MISSING` in the
   parity matrix.

## 4. What remains genuinely unknown

These are the questions the blocked research would have answered. Recording
them is more useful than guessing:

| Question | Why it matters | Blocks |
|---|---|---|
| What is Laravel's actual supported-version window? | Defines the credible LTS promise | Release policy |
| What does Symfony's LTS cost to maintain? | Sizes the backport burden | Maintenance plan |
| What is Spring Boot's OSS vs commercial split? | Defines what "enterprise support" means | Commercial model |
| What is Rust's MSRV and edition policy in practice? | Defines KELSON's MSRV obligation | Compatibility policy |
| What are real compile-time penalties for Rust frameworks? | Honest positioning vs interpreted languages | Performance section |
| Does WASM work as a plugin model in practice? | KELSON's headline differentiator | Extension strategy |
| What actually happened in xz-utils CVE-2024-3094? | Informs supply-chain design | Release security |

Each needs a working search endpoint or a human researcher.

## 5. What this document does not claim

- That KELSON is better than any competitor. Section 3 of the parity matrix
  lists seven differentiators, all `IMPLEMENTED_UNVERIFIED`.
- That the blocked ecosystems behave like the JS one. They may not; the JS
  patterns are documented, the others are assumed.
- That the recommendation in Â§2 is ratified. It is `PROPOSED`.

## 6. Next actions

1. **Restore the search endpoint**, or assign a human to close the four
   `BLOCKED` research areas.
2. **Ratify the compile-time composition decision** (Â§2) so the DI question
   stops being open.
3. **Fix the on-ramp.** `kelson new` producing a compiling, servable
   application is worth more than any remaining research, because it makes
   every other evaluation possible.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-09 | 1.0.0 | Synthesised from delivered JS research and repository measurement; four ecosystems recorded BLOCKED |
