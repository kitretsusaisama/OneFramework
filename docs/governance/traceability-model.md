---
doc_id: EGHIL-GOV-010
title: Traceability Model
document_type: governance
domain: governance

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - quality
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
related_evidence:
  - docs/registry/requirements.json
  - docs/registry/tests.json
  - docs/registry/evidence.json
  - docs/registry/releases.json
related_releases: []

review_cycle: on-change
---

# Traceability Model

How a business need becomes a released capability, and how an auditor walks that
chain backwards to check any single claim.

## 1. The chain

```mermaid
flowchart TD
    BR[BR-NNNN<br/>business requirement] --> REQ[REQ-NNNN<br/>system requirement]
    REQ --> ARCH[ARCH-NNNN<br/>architecture position]
    ARCH --> ADR[ADR-NNNN<br/>decision record]
    ADR --> SPEC[SPEC-NNNN<br/>technical specification]
    SPEC --> PKG[package<br/>crates/ or platform/]
    PKG --> API[API-NNNN<br/>public interface]
    API --> IMPL[implementation<br/>source file]
    IMPL --> TEST[TEST-NNNN<br/>verification]
    TEST --> EVID[EVID-NNNN<br/>evidence record]
    EVID --> REL[REL-NNNN<br/>release]
    REL --> DEP[deployment]
    DEP --> OPS[OPS-NNNN<br/>runbook]
    OPS --> FEED[monitoring and feedback]
    FEED -.reopens.-> REQ
```

Every arrow is a field in a registry, not a convention. An auditor follows the
fields; they do not have to read prose to find the next link.

## 2. Identifier allocation

| Prefix | Registry | Allocated by |
|---|---|---|
| `BR-NNNN` | `docs/registry/requirements.json` | Documentation architect |
| `REQ-NNNN` | `docs/registry/requirements.json` | Documentation architect |
| `ARCH-NNNN` | `docs/architecture/` | Architecture owner |
| `ADR-NNNN` | `docs/architecture/adr-register.md` | Architecture owner |
| `SPEC-NNNN` | `docs/specifications/` | Specification owner |
| `API-NNNN` | `platform/eghil-contracts/api-registry.toml` | `cargo xtask surface` |
| `TEST-NNNN` | `docs/registry/tests.json` | QA architect |
| `EVID-NNNN` | `docs/registry/evidence.json` | QA architect |
| `REL-NNNN` | `docs/registry/releases.json` | Release engineer |
| `OPS-NNNN` | `docs/registry/runbooks.json` | SRE architect |

Existing identifiers in `platform/eghil-contracts/api-registry.toml` are **not**
reallocated. The registry is authoritative and `cargo xtask surface` validates
it.

## 3. Required links

Each registry entry declares its neighbours. `check_traceability.py` refuses:

| Broken link | Refusal code |
|---|---|
| A `REQ` with no `BR` parent | `TRACE-REQ-ORPHAN-BUSINESS` |
| A `REQ` with no `related_tests` | `TRACE-REQ-UNVERIFIED` |
| A `REQ` with no `related_packages` | `TRACE-REQ-NO-IMPLEMENTATION` |
| An `ADR` with no status | `TRACE-ADR-NO-STATUS` |
| An `ADR` referenced by source but absent from the register | `TRACE-ADR-MISSING-DOCUMENT` |
| A public API entry with no `path` | `TRACE-API-NO-PATH` |
| A `PKG` with no owner | `TRACE-PKG-NO-OWNER` |
| A `SEC` control with no verification reference | `TRACE-SEC-UNVERIFIED` |
| A `REL` naming an `EVID` that does not resolve | `TRACE-REL-EVIDENCE-MISSING` |
| An `OPS` runbook with no owner | `TRACE-OPS-NO-OWNER` |

At `7bf91e3` the registry is seeded from what the tree can prove. Most entries
will fail several of these checks — which is the correct output. A traceability
report that is all green on a tree in this state would be measuring the
checker, not the repository.

## 4. Honest reporting

`check_traceability.py` emits four counts per requirement, and never a single
"coverage" percentage:

| Column | Meaning |
|---|---|
| `chain_complete` | Every link present and resolving |
| `chain_partial` | At least one link present |
| `chain_absent` | Requirement recorded, nothing links from it |
| `blocked_by_owner` | The next link cannot be created because no owner exists |

The last column matters most here: with 79 unowned packages and 253 unowned
documents, most chains are blocked on assignment rather than on engineering.

## 5. Worked example — a real chain in this repository

`claims.toml` already contains one complete, checkable chain. Take
`unsafe-surface-is-a-frozen-register`:

| Link | Value | Source |
|---|---|---|
| Requirement | An unsafe site cannot enter the tree unreviewed | `claims.toml` |
| Check | `UNSAFE-SITE-UNREVIEWED` | emitted by `cargo xtask unsafe-inventory` |
| Gate | `SEC-002` | `conformance/acceptance-matrix.csv` row 26 |
| Inventory | `conformance/unsafe-inventory.toml` | present |
| Claim status | `enforced` | `claims.toml` |

This chain is **structurally complete**: every link resolves to a real file.
What it does not yet have is a recorded CI run bound to a commit — the gate row
says `PASSED` without evidence, so the chain terminates one link short of
`EVID`. That is the difference between `STATIC_PASS` and `QUALIFIED`, and it is
exactly the gap `check_traceability.py` reports.

## 6. What this model does not do

- It does not create requirements. Seeded requirements come from existing
  artefacts (`claims.toml`, `conformance/acceptance-matrix.csv`,
  `docs/refactor/P1/*`) and say so in their `source` field.
- It does not certify a chain. A complete chain of `SOURCE_PRESENT` links
  proves traceability, not correctness.
- It does not close gaps. A gap stays reported until an owner closes it.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Initial model at commit `7bf91e3` |
