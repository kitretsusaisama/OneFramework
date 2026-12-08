---
doc_id: KELSON-GOV-026
title: Technical Debt Register
document_type: audit-report
domain: governance

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: f6296b7b369482e64b533163f6746e3de199541d

related_adrs: []
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence: []
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Technical Debt Register

Debt recorded from measurement, ordered by what it blocks.

| ID | Debt | Evidence | Blocks |
|---|---|---|---|
| TD-01 | 0 of 79 packages owned | every `Cargo.toml` has no owner field; no CODEOWNERS | All ratification |
| TD-02 | 33 ADR identifiers cited, 0 documents | `docs/documentation-audit/adr-citation-matrix.csv` | Architectural authority |
| TD-03 | Nine documentation families, none authoritative | `12-documentation-audit.md` | A single source of truth |
| TD-04 | Release pipeline never executed | `11-release-audit.md` | Any distribution claim |
| TD-05 | No database qualified | 0 recorded PostgreSQL/MySQL runs | Persistence claims |
| TD-06 | 11 xtask gates not wired into CI | `09-build-and-ci-audit.md` | Regression detection |
| TD-07 | CLI and 15 generators never run | `tooling/kelson-cli` has no execution record | Developer onboarding |
| TD-08 | `conformance/acceptance-matrix.csv` all-PASSED with no evidence | 69/69 rows, 6 evidence files absent | Trust in the gate register |
| TD-09 | Three competing master plans, untracked | `02dec2026/` | Roadmap coherence |
| TD-10 | `0` of 79 crates have a README | `01-repository-inventory.md` | Discoverability |

Debt without a named owner cannot be paid down. That is why TD-01 sits first.

