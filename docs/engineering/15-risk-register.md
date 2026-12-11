---
doc_id: EGHIL-GOV-027
title: Engineering Risk Register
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

# Engineering Risk Register

| ID | Risk | Severity | Evidence |
|---|---|---|---|
| R-01 | Tenant isolation unproven on either engine | Critical | `claims.toml` static scan only; 0 DB runs |
| R-02 | MySQL tenant shipment covers 11 of 64 relations | Critical | `README.md` Â§KF10 |
| R-03 | Durable execution guarantees all `NOT_RUN` | Critical | outbox/inbox/lease/fencing untested against a DB |
| R-04 | Worker claims jobs but handlers never run | High | 6 of 30 `eghil-host-worker` tests |
| R-05 | Release artifacts unverifiable | High | no release ever produced |
| R-06 | No owner for any package | High | TD-01 |
| R-07 | Chambers: 33 missing ADRs leave rules uncited | High | TD-02 |
| R-08 | Documentation decay after unification | Medium | no doc gate in CI |
| R-09 | Compile-time and binary-size cost unmeasured | Medium | `08-performance-audit.md` |
| R-10 | WASM sandbox escape untested | Medium | `eghil-wasm` has no hostile-guest test |

