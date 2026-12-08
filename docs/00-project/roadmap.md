---
doc_id: KELSON-PROJ-008
title: Executable Implementation Roadmap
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
  - docs/engineering/feature-status.csv
  - docs/engineering/17-developer-journey-audit.md
  - docs/engineering/14-architecture-conflicts.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: quarterly
---

# Executable Implementation Roadmap

Directive Steps 9 and 10: all work ranked by dependency, business value,
security risk, developer impact and complexity, with an executable sequence.

Every item has a command that proves it done. Nothing is ranked by how
interesting it is.

## 1. The dependency graph

```mermaid
flowchart LR
    subgraph done [Done]
        D1[Build + test triage<br/>233 to 85 failures]
        D2[Forensic audit]
        D3[kelson new scaffold<br/>VERIFIED]
    end
    subgraph unblock [Unblocked now]
        U1[Cut 2 dependency inversions]
        U2[Wire 11 gates into CI]
        U3[Backlog to zero]
        U4[Qualify PostgreSQL]
        U5[Fix worker dispatch]
        U6[Kernel async-free check]
    end
    subgraph infra [Needs infrastructure]
        I1[Qualify MySQL]
        I2[Adversarial cross-tenant]
        I3[First release 0.1.0]
    end
    subgraph decide [Needs a human decision]
        H1[Assign 9 owners]
        H2[Recover 33 ADRs]
        H3[Ratify ADR-0001]
        H4[Ratify plan authority]
    end
    D1 --> U3
    D2 --> U2
    D3 --> I3
    U1 --> I1
    U4 --> I1
    U4 --> I2
    U3 --> I3
    H1 --> I3
    H2 --> I3
```

Reading it: the left column is finished work, and the **two bottom rows are the
real constraints**. `decide` blocks `infra`, which blocks nothing else â€” but
`infra` is where every external claim lives.

## 2. Ranking method

| Axis | How scored |
|---|---|
| **Dependency** | How many other items it blocks (0â€“3) |
| **Value** | What a developer or buyer gains (0â€“3) |
| **Security risk if not done** | 0â€“3 |
| **Developer impact** | 0â€“3 |
| **Complexity** | 1 (small) â€“ 3 (large) â€” divided out |

Priority = (dependency + value + security + developer impact) / complexity.
Reproducible by hand from the table.

## 3. The ranked backlog

| # | Task | Dep | Val | Sec | DX | Cx | Score | Blocks |
|---|---:|---:|---:|---:|---:|---:|---|
| **U1** | Cut the 2 dependency inversions | 1 | 2 | 0 | 0 | 1 | **5.0** | Clean layering |
| **U2** | Wire 11 xtask gates into CI | 3 | 2 | 2 | 1 | 1 | **8.0** | Regression detection |
| **U3** | Test backlog 85 â†’ 0 | 3 | 3 | 2 | 2 | 2 | **5.0** | Release |
| **U4** | Qualify PostgreSQL end to end | 3 | 3 | 3 | 2 | 2 | **5.5** | MySQL, release, tenancy |
| **U5** | Fix `keel-host-worker` dispatch | 2 | 3 | 2 | 2 | 2 | **4.5** | Durability claims |
| **U6** | Kernel `async fn` check | 0 | 1 | 0 | 1 | 1 | **3.0** | Kernel integrity |
| **H1** | Assign 9 domain owners | 3 | 3 | 3 | 3 | 1 | **12.0** | Everything ratified |
| **H2** | Recover or re-ratify 33 ADRs | 3 | 3 | 2 | 1 | 3 | **3.0** | Architectural authority |
| **H3** | Ratify ADR-0001 (composition) | 2 | 2 | 0 | 2 | 1 | **6.0** | Developer guidance |
| **H4** | Ratify research plan authority | 1 | 1 | 0 | 1 | 1 | **3.0** | Roadmap coherence |
| **I1** | Qualify MySQL independently | 2 | 2 | 3 | 1 | 2 | **4.0** | Two-engine claim |
| **I2** | Adversarial cross-tenant suite | 2 | 2 | 3 | 1 | 2 | **4.0** | Tenant isolation claim |
| **I3** | First release 0.1.0 | 3 | 3 | 2 | 3 | 3 | **3.7** | Distribution |

### The three results worth noting

1. **H1 scores highest (12.0)** and costs almost nothing to execute. Assigning
   nine owners is a meeting, not an engineering project, and it unblocks the
   entire right-hand side of the graph. Nothing else has that leverage.

2. **U2 scores 8.0.** Wiring the eleven dormant gates into CI is a small change
   with outsized value: today a broken fusion, drifted API surface, missing docs
   corpus or unsafe-inventory mismatch lands silently.

3. **I3 (first release) scores lowest per unit of complexity** â€” and it is still
   necessary. That is the correct reading: it is expensive and it depends on
   almost everything else. It should be *last*, not first.

## 4. The execution sequence

### Wave 1 â€” this week, no dependencies

| Task | Proof it is done |
|---|---|
| **U1** Cut 2 inversions | `python tools/audit/arch_audit.py` reports `cross_generation_dependencies: 3` (down from 5) |
| **U2** Wire 11 gates | A workflow runs every gate; breaking one fails the build |
| **U6** Kernel async check | `crates/kernel` contains no `async fn`, enforced by a test |
| **H1** Assign owners | Nine domains in Â§4 of `target-architecture.md` get names |

### Wave 2 â€” needs infrastructure

| Task | Proof |
|---|---|
| **U4** PostgreSQL | 58 migrations apply from empty; persistence lane green; 7 `DB_ERROR` failures resolve |
| **U3** Backlog | `cargo test --workspace --all-features` â†’ 0 failures |
| **U5** Worker dispatch | The soak test observes 40 dispatches, not 0 |
| **I1** MySQL | Same suite passes on MySQL, independently |

### Wave 3 â€” needs a stable base

| Task | Proof |
|---|---|
| **I2** Cross-tenant | Adversarial read refused on **both** engines |
| **I3** Release 0.1.0 | `just fuse-check` byte-identical; signed artifact; `install/tests/run.sh` passes |
| **D-new** `kelson dev` serves | `kelson dev` starts a server instead of returning `dry_run: true` |

## 5. What is deliberately deferred

| Deferred | Why |
|---|---|
| Package registry | Needs a released artifact first |
| LTS policy | Needs a release history to promise anything about |
| Performance benchmarks | Needs a working database and a stable build |
| Full 25-diagram set | Diagrams of unbuilt architecture are fiction |
| `migrations/` in the scaffold | The migration format is not settled |
| Competitive research (4 areas) | `BLOCKED` â€” no network |

Deferral is a decision, not an omission. Each has a prerequisite named.

## 6. The honest bottleneck

Every wave is gated by something this programme cannot supply:

| Wave needs | Only a human can provide |
|---|---|
| Wave 1 | An owner assignment (a meeting) |
| Wave 2 | A working PostgreSQL/MySQL instance |
| Wave 3 | Ratified ownership + recovered ADRs |

The engineering path is clear and the work is bounded. What is missing is
**people and infrastructure**, not analysis.

## 7. What this roadmap does not promise

- A date. Effort estimates are relative complexity, not calendar time, because
  no one is assigned to measure velocity.
- That 3,981 test functions become green. Some failures are wrong assertions.
- That KELSON reaches parity with any competitor. Â§5 of the parity matrix lists
  seven differentiators, all `IMPLEMENTED_UNVERIFIED`; proving them is Track E
  and comes after Wave 3.

## 8. Reproducing the ranking

```bash
python tools/audit/repo_audit.py    # the 85 failures, 47 capabilities
python tools/audit/arch_audit.py    # the 5 inversions
python tools/audit/metrics.py       # current counts
```

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-09 | 1.0.0 | Ranked from measured state at `7a76d8d` |
