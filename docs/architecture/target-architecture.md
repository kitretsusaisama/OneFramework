---
doc_id: EGHIL-ARCH-002
title: Target Architecture and Package Ownership
document_type: architecture
domain: architecture

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - executive

classification: internal

created: 2026-12-09
updated: 2026-12-09

source_commit: 7a76d8d

related_adrs:
  - ADR-0001
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence:
  - docs/engineering/audit-summary.json
  - docs/engineering/package-generations.csv
  - docs/engineering/architecture-conflicts.csv
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Target Architecture and Package Ownership

Directive Steps 7. What the architecture should be, what it is, and the exact
gap between them â€” derived from the measurements in
[`14-architecture-conflicts.md`](../engineering/14-architecture-conflicts.md).

## 1. The target: two layers, one facade

```mermaid
flowchart TB
    subgraph app [Application]
        A[Developer code]
    end
    subgraph facade [Facade â€” one published crate]
        F["eghil / eghil"]
    end
    subgraph umbrella [Umbrella â€” 9 packages]
        U[crates/*]
    end
    subgraph base [Foundation â€” n packages]
        B["crates/kernel + platform/eghil-*"]
    end
    subgraph adapters [Adapters]
        AD["crates/adapters"]
    end
    A --> F
    F --> U
    U --> B
    U --> AD
    AD --> B
    B -.->|must not| U
    AD -.->|must not| U
```

**The rule:** dependency arrows never point up. The current tree breaks it five
times; three are the kernel migration and two are real inversions.

## 2. What the tree is today

| Generation | Packages | Lines | Fate |
|---|---:|---:|---|
| `platform/eghil-*` granular | 58 | 265,146 | **Retains the real implementations** |
| `crates/*` umbrella | 9 | 92,728 | **The intended composition layer** |
| `framework/eghil` facade | 1 | 2,890 | **The published surface** |
| tooling | 5 | 12,071 | Stays |
| examples | 10 | 8,861 | Stays, must be tested |
| conformance fixtures | 4 | â€” | Stays, must be built |
| automation | 2 | â€” | Stays |

The granular layer is **not** to be deleted. It holds 265k of 421k lines and the
actual implementations. The target is not "delete platform/" â€” it is "make
`crates/*` compose it, and stop the two inversions."

**This is the opposite of what a naive cleanup would do.** Flattening or
deleting the granular layer would discard the majority of the working code.

## 3. The five upward edges

| From | To | Verdict |
|---|---|---|
| `platform/eghil-core` | `crates/kernel` | Kernel migration; expected |
| `platform/eghil-repo-orders` | `crates/kernel` | Kernel migration; expected |
| `platform/eghil-runtime-control` | `crates/kernel` | Kernel migration; expected |
| `platform/eghil-runtime-control` | `crates/runtime` | **Real inversion â€” cut** |
| `platform/eghil-http` | `crates/platform-services` | **Real inversion â€” cut** |

Two edges. That is the entire structural debt, and it is small.

## 4. Package ownership

**Every package is `UNASSIGNED`.** No CODEOWNERS file exists. Assigning
accountability is a human act and this document does not invent owners.

What it does provide is the *shape* ownership must take, derived from what the
packages actually do:

| Domain | Packages | Ownership unit |
|---|---|---|
| Foundation | `crates/kernel`, `eghil-core`, `eghil-context`, `eghil-contracts`, `eghil-contract`, `eghil-validation`, `eghil-lifecycle`, `eghil-adapter-kit` | One owner â€” this is one contract surface |
| HTTP and views | `eghil-http`, `eghil-views`, `eghil-http-client`, `eghil-export` | One owner |
| Data | `eghil-entities`, `eghil-query`, `eghil-transaction`, `eghil-models`, `crates/adapters` | One owner â€” engine differences make split ownership unsafe |
| Identity and tenancy | `eghil-identity`, `eghil-policies`, `eghil-scopes`, `eghil-tenancy`, `eghil-ownership`, `eghil-elevation`, `eghil-tokens`, `eghil-sessions` | One owner â€” the isolation claim crosses all eight |
| Durable execution | `eghil-jobs`, `eghil-events`, `eghil-scheduler`, `eghil-pipeline`, `eghil-buffer` | One owner â€” outbox/inbox/lease/fencing is one protocol |
| Runtime | `eghil-runtime-control`, `eghil-runtime-data-plane`, `eghil-engine`, `crates/runtime`, `crates/application`, `eghil-application-host`, `eghil-composition` | One owner |
| Observability | `eghil-logging`, `eghil-metrics`, `eghil-tracing`, `eghil-telemetry`, `eghil-audit` | One owner |
| Extensions | `eghil-wasm`, `eghil-sdk`, `eghil-module-*`, `eghil-mcp`, AI crates | One owner |
| Supply chain | `eghil-integrity`, `eghil-deployment`, `crates/release`, `crates/build` | One owner |
| Tooling | `tooling/*`, `xtask`, `automation/*` | One owner |

**Nine owners** would cover 90 packages. That is the minimum viable ownership
structure â€” small enough that nine people could hold it, large enough that no
domain is split across owners who cannot see each other's decisions.

## 5. Public API policy

`platform/eghil-contracts/api-registry.toml` is authoritative and enforced by
`cargo xtask surface`: 58 entries, four stability tiers, and a required
executable adaptation rule for every deprecated entry.

That mechanism is good. The policy gap is that **nothing states what the tiers
mean in practice**:

| Tier | What a consumer may assume | Enforcement today |
|---|---|---|
| `stable` | Breaking change requires a major version | Registry tier only â€” no test |
| `beta` | May change in a minor with notice | Registry tier only |
| `experimental` | May change any time | Registry tier only |
| `deprecated` | Removal scheduled; codemod exists | **Enforced** â€” `surface` refuses without an adaptation rule |

**Decision required:** the workspace version is `0.1.0`, and under semver nothing
is stable before 1.0.0. A `stable` tier inside a 0.1.0 crate is an intention,
not a guarantee. Either publish 1.0.0 or state plainly that all four tiers are
advisory until then.

## 6. Application profiles

The CLI already implements four profiles (`starter`, `saas`, `business`,
`enterprise`) that map to composition manifests in `eghil-composition`. The
directive asks for three (Standard, Advanced, Enterprise).

**Recommendation, `PROPOSED`:** keep the four the code already has rather than
remapping to three. Renaming a working enum to match a document costs migration
work and buys nothing. Record the four as the profiles, and document which
capabilities each pulls.

## 7. Kernel boundary

`crates/kernel` is 4,023 lines, 56 files, 4 external dependencies (`serde`,
`thiserror`, `time`, `uuid`), zero workspace dependencies.

That is a genuinely good kernel: small, dependency-light, and the only crate
everything may depend on.

The claim that it is **async-free** (`ADR-0051`, which does not exist) was
**unenforced** until this programme added `cargo xtask kernel-async-free`. The
constraint now has a control: the gate scans `crates/kernel/src` after stripping
comments, and fails on any `async fn`, `impl Future` or async-runtime dependency.

It is verified both ways — it passes on the current tree, and it **fails** when a
probe file containing `pub async fn violates() {}` is added. A gate that cannot
fail protects nothing, so that second check is the one that matters.

## 8. What must happen, in dependency order

| # | Action | Blocks | Effort |
|---|---|---|---|
| 1 | Assign nine domain owners | Everything downstream | Human decision |
| 2 | Recover or re-ratify the 33 missing ADRs | Architectural authority | Human decision |
| 3 | Cut `eghil-http â†’ platform-services` | Clean layering | Small |
| 4 | Cut `eghil-runtime-control â†’ runtime` | Clean layering | Small |
| 5 | ~~Add a check that `crates/kernel` contains no `async fn`~~ **DONE — `cargo xtask kernel-async-free`** | Kernel constraint is now enforced | Done |
| 6 | Publish 1.0.0 or downgrade all API tiers to advisory | API honesty | Decision + work |
| 7 | Retire `platform/eghil-core` after dependents move | Two-layer target | Medium |

Items 3, 4 and 5 are small and unblocked. Items 1, 2 and 6 need people.

## 9. Honest status

| Claim | Term |
|---|---|
| Three generations, quantified | `STATIC_PASS` |
| Five upward edges, two are real debt | `STATIC_PASS` |
| Kernel has 4 external deps and no workspace deps | `STATIC_PASS` |
| Kernel is async-free | **`STATIC_PASS`** — enforced by `cargo xtask kernel-async-free`, verified failing on a probe violation |
| Nine owners would suffice | **`PROPOSED`** â€” needs ratification |
| Two-layer target is achievable without deleting work | **`PROPOSED`** |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-09 | 1.0.0 | Target architecture and ownership shape derived from measurement |
