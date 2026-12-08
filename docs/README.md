---
doc_id: KELSON-PROJ-005
title: KELSON Documentation System
document_type: index
domain: project

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - security
  - operations
  - quality
  - executive
  - external-developer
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
  - docs/documentation-audit/audit-summary.md
  - docs/documentation-audit/documentation-health.json
related_releases: []

review_cycle: on-change
---

# KELSON Documentation System

The entry point to every document in this repository. Start here, pick your
role or your question, and follow the link.

## 1. Read this first

This documentation set is **honest about what it knows.** At source commit
`7bf91e3`:

| Fact | State |
|---|---|
| Documents inventoried | 253 before this programme |
| Workspace packages | 79, of which **0 have an assigned owner** |
| Architecture decisions cited in source | 33, of which **0 have documents** |
| Test functions in source | 4,022 |
| Workspace build | **passes** — `cargo check --workspace`, 79 members, first recorded build |
| Tests executed | 338 targets: **3,166 pass, 233 fail, 93.1%**; ≥107 failures are disk-caused |
| Acceptance gates marked `PASSED` with evidence | **0 of 69** |

If you read only one more page, read
[Engineering Maturity](governance/engineering-maturity.md). It explains why
"documented" and "works" are different words.

## 2. Choose your path

| You are | Start with | Then |
|---|---|---|
| **Executive / product** | [Executive Overview](00-project/executive-overview.md) | [Risk Register](00-project/risk-register.md) |
| **New engineer** | [Developer Guide](developer-guide/README.md) | [Architecture Overview](architecture/README.md) |
| **Architect** | [Architecture Overview](architecture/README.md) | [ADR Register](architecture/adr-register.md) |
| **Subsystem owner** | [Subsystem Contract](subsystems/README.md) | [Kernel](subsystems/kernel-and-foundation.md) |
| **Security reviewer** | [Security Index](security/README.md) | [Identity and Tenancy](subsystems/identity-and-tenancy.md) |
| **Operator / SRE** | [Operations Index](operations/README.md) | [Data and Adapters](subsystems/data-and-adapters.md) |
| **QA engineer** | [Quality Index](quality/README.md) | [Durable Execution](subsystems/durable-execution.md) |
| **Release engineer** | [Build and Release](build-release/README.md) | [Compatibility](compatibility/README.md) |
| **Auditor** | [Source Authority](governance/source-authority-register.md) | [`documentation-audit/`](documentation-audit/audit-summary.md) |
| **Documentation author** | [Documentation Standard](governance/documentation-standard.md) | [Templates](templates/README.md) |

## 3. The mind map

```mermaid
mindmap
  root((KELSON<br/>Documentation))
    Project
      Charter
      Executive Overview
      Glossary
      Risk Register
    Governance
      Standard
      Metadata Schema
      Identifier Registry
      Lifecycle
      Engineering Maturity
      Evidence Vocabulary
      Ownership and RACI
      Source Authority
      Traceability
    Architecture
      Overview
      ADR Register
        thirty-three missing
      Constitution draft
      Foundation registers
    Subsystems
      Kernel
      Application Lifecycle
      Configuration
      Identity and Tenancy
      Durable Execution
      Data and Adapters
      WASM Modules
      Runtime Control
    Security
      Trust Boundaries
      Threat Model
      Controls
    Quality
      Test Strategy
      Conformance
      Evidence
    Build and Release
      Fusion
      Signing
      Provenance
      SBOM
    Operations
      Deployment
      Runbooks
      Recovery
    Compatibility
      MSRV
      API Tiers
      Databases
    Registry
      Requirements
      Evidence
      Tests
      Releases
      Runbooks
      Domains
    Audit
      Inventory
      Conflicts
      Gaps
      Coverage
```

## 4. The document domains

Fourteen domains, mirroring the target architecture. State is measured by
`python tools/docs/check_coverage.py`.

| Domain | Directory | Contents |
|---|---|---|
| Project | [`00-project/`](00-project/project-charter.md) | Charter, executive summary, glossary, risks |
| Governance | [`governance/`](governance/README.md) | The rules this documentation is measured against |
| Architecture | [`architecture/`](architecture/README.md) | Structure, decisions, dependency rules |
| Kernel | `kernel/` | Reserved; kernel detail lives in subsystems |
| Specifications | `specifications/` | Reserved; see `specs/release/` for the existing schemas |
| Subsystems | [`subsystems/`](subsystems/README.md) | Nine evidence-backed specifications |
| Developer experience | [`developer-guide/`](developer-guide/README.md) | Build, test, run, troubleshoot |
| API | `api/` | Reserved; authoritative registry is `platform/keel-contracts/api-registry.toml` |
| Database | [`database/`](database/README.md) | PostgreSQL and MySQL, independently |
| Security | [`security/`](security/README.md) | Trust boundaries and controls |
| Quality | [`quality/`](quality/README.md) | What verification exists and what it shows |
| Build and release | [`build-release/`](build-release/README.md) | Fusion, signing, provenance |
| Operations | [`operations/`](operations/README.md) | Deployment, runbooks, recovery |
| Compatibility | [`compatibility/`](compatibility/README.md) | MSRV, API tiers, support envelope |

Directories marked "reserved" hold no authored document yet. That is recorded in
`documentation-audit/documentation-gap-register.csv` with an acceptance
criterion — not hidden behind an empty page.

## 5. The machine-readable layer

| Registry | What it holds | Authoritative? |
|---|---|---|
| [`../Cargo.toml`](../Cargo.toml) | Workspace membership | **Yes** |
| [`../deps-policy.toml`](../deps-policy.toml) | Dependency allow-lists, topology classes | **Yes** |
| [`../claims.toml`](../claims.toml) | 25 doc claims, each naming its enforcing check | **Yes** |
| [`../platform/keel-contracts/api-registry.toml`](../platform/keel-contracts/api-registry.toml) | 58 public API entries | **Yes** |
| [`../conformance/unsafe-inventory.toml`](../conformance/unsafe-inventory.toml) | Reviewed unsafe register | **Yes** |
| [`registry/requirements.json`](registry/requirements.json) | Requirements seeded from real artefacts | Seed |
| [`registry/evidence.json`](registry/evidence.json) | Evidence records, each stating limits | Seed |
| [`registry/tests.json`](registry/tests.json) | Verification surface | Seed |
| [`registry/runbooks.json`](registry/runbooks.json) | 18 procedures, all `NOT_RUN` | Seed |
| [`registry/releases.json`](registry/releases.json) | **Empty by design** — no release exists | Seed |
| [`registry/documents.json`](registry/documents.json) | Every identified document | Generated |

`docs/registry/documents.json` is regenerated from frontmatter and must never be
hand-edited.

## 6. The audit evidence

| Artifact | What it shows |
|---|---|
| [`audit-summary.md`](documentation-audit/audit-summary.md) | The measured baseline |
| [`inventory.csv`](documentation-audit/inventory.csv) | Every document, classified |
| [`implementation-status-conflicts.csv`](documentation-audit/implementation-status-conflicts.csv) | 6 claims contradicted by the tree |
| [`adr-citation-matrix.csv`](documentation-audit/adr-citation-matrix.csv) | 33 ADR ids and their citing files |
| [`evidence-reference-matrix.csv`](documentation-audit/evidence-reference-matrix.csv) | Which accepted evidence exists |
| [`broken-links.csv`](documentation-audit/broken-links.csv) | 44 legacy links, recorded not repaired |
| [`documentation-gap-register.csv`](documentation-audit/documentation-gap-register.csv) | Every gap with an acceptance criterion |
| [`coverage-report.md`](documentation-audit/coverage-report.md) | Seven independent coverage dimensions |
| [`traceability-report.md`](documentation-audit/traceability-report.md) | Chain state per requirement |

All are **generated**. Regenerate rather than edit:

```bash
python tools/docs/doc_audit.py
```

## 7. The retained material

Five families predate this standard and are kept as evidence. None is
authoritative; see [Source Authority](governance/source-authority-register.md).

| Location | Files | Role |
|---|---|---|
| [`handbook/`](handbook/README.md) | 26 | Narrative overview of the workspace as built |
| [`engineering/`](engineering/KF00-REPOSITORY-INTEGRITY.md) | 78 | KF00–KF15 implementation records |
| [`refactor/P0/`](refactor/P0/README.md) | 32 | RF01–RF18 source audit and constitution draft |
| [`refactor/P1/`](refactor/P1/DEEP-INDEX.md) | 44 | R0–R8 execution plans and traceability |
| [`audits/`](audits/) | 76 | Prior forensic audits and baselines |

## 8. Verifying this documentation

Eight validators, standard library only:

```bash
python tools/docs/doc_audit.py              # regenerate the inventory
python tools/docs/validate_metadata.py      # frontmatter contract
python tools/docs/check_links.py            # links and anchors
python tools/docs/check_duplicate_ids.py    # ids, headings, collisions
python tools/docs/check_registry.py         # schema + cross-references
python tools/docs/check_traceability.py     # requirement chains
python tools/docs/check_coverage.py         # seven coverage dimensions
python tools/docs/gen_documents_registry.py --check
```

Or run all of them:

```bash
python tools/docs/report_health.py
```

**No CI workflow runs any of these.** They are defined, tested and green
locally; wiring them is a separate change to `.github/workflows/`.

## 9. What this documentation does not claim

- That KELSON compiles, runs, or passes its tests.
- That any capability is qualified or production-approved.
- That any owner, reviewer or approval exists. All are `UNASSIGNED`.
- That the 33 architectural decisions have been recovered.
- That the acceptance matrix is accurate.

Each of those is a recorded gap with an acceptance criterion, not an omission.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Master navigation authored at `7bf91e3` |
