---
doc_id: KELSON-GOV-028
title: Target State Definition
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

# Target State Definition

What "done" means, expressed as commands that exit non-zero on regression.

| Capability | Command | Required | Current |
|---|---|---|---|
| Builds on 3 OS | `cargo check --workspace --all-targets` | exit 0 | `STATIC_PASS` on Windows |
| Tests green | `cargo test --workspace --all-features` | 0 failures | see build evidence |
| Gates green | `python tools/audit/gates.py` | all pass | partial |
| PostgreSQL qualified | conformance suite | pass | `NOT_RUN` |
| MySQL qualified | conformance suite | pass | `NOT_RUN` |
| Release reproducible | `just fuse-check` | byte-identical | `NOT_RUN` |
| Release shippable | signed artifact + installer | verifies | `NOT_RUN` |
| Upgrade proven | upgrade fixture vNâ†’vN+1 | pass | `NOT_RUN` |
| Developer can start | `kelson new` â†’ `dev` â†’ `release` | executes | `NOT_RUN` |

"Battle-tested" is not an adjective in this programme. It is this table,
with every row passing.

