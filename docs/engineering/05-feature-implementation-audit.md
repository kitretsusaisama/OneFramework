---
doc_id: EGHIL-GOV-022
title: Feature Implementation Audit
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

# Feature Implementation Audit

One status per feature, drawn from the directive's vocabulary. The
assignment rule is stated so a reader can check it:

| Status | Rule applied |
|---|---|
| `MISSING` | no implementation symbol found anywhere in source |
| `DESIGNED_ONLY` | a schema or spec exists but no implementation |
| `PROTOTYPE` | implementation exists, zero test functions |
| `IMPLEMENTED_UNVERIFIED` | implementation and tests exist, no recorded run |
| `IMPLEMENTED_VERIFIED` | implementation, tests, **and** a recorded passing run |
| `BLOCKED` | implementation exists but a known gate prevents use |

**No feature in this repository is `IMPLEMENTED_VERIFIED`**, because the only
recorded run is `docs/documentation-audit/build-evidence.md`, and it does not
run these subsystems against a real dependency.

## Status distribution

| Status | Features |
|---|---:|
| `IMPLEMENTED_UNVERIFIED` | 47 |

## Every feature

| Feature | Owning crate | LOC | Tests | Status |
|---|---|---:|---:|---|
| HTTP routing | `eghil-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| HTTP middleware | `eghil-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| CSRF protection | `eghil-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| Sessions | `eghil-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| Encrypted cookies | `eghil-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| Flash messages | `eghil-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| Signed URLs | `eghil-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| File uploads | `eghil-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| API resources | `eghil-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| JWT | `eghil-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| Pagination | `eghil-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| Security headers | `eghil-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| Query builder | `eghil-query` | 5,827 | 87 | `IMPLEMENTED_UNVERIFIED` |
| ORM models | `eghil-entities` | 14,054 | 156 | `IMPLEMENTED_UNVERIFIED` |
| ORM relationships | `eghil-entities` | 14,054 | 156 | `IMPLEMENTED_UNVERIFIED` |
| Soft deletes | `eghil-entities` | 14,054 | 156 | `IMPLEMENTED_UNVERIFIED` |
| Attribute casts | `eghil-entities` | 14,054 | 156 | `IMPLEMENTED_UNVERIFIED` |
| Route model binding | `eghil-entities` | 14,054 | 156 | `IMPLEMENTED_UNVERIFIED` |
| Template engine | `eghil-views` | 8,879 | 121 | `IMPLEMENTED_UNVERIFIED` |
| Template linting | `eghil-views` | 8,879 | 121 | `IMPLEMENTED_UNVERIFIED` |
| Reactive components | `eghil-views` | 8,879 | 121 | `IMPLEMENTED_UNVERIFIED` |
| Validation | `eghil-validation` | 5,639 | 54 | `IMPLEMENTED_UNVERIFIED` |
| Identity | `eghil-identity` | 1,734 | 17 | `IMPLEMENTED_UNVERIFIED` |
| Policies / gates | `eghil-policies` | 941 | 13 | `IMPLEMENTED_UNVERIFIED` |
| Scopes / abilities | `eghil-scopes` | 419 | 12 | `IMPLEMENTED_UNVERIFIED` |
| Elevation | `eghil-elevation` | 485 | 12 | `IMPLEMENTED_UNVERIFIED` |
| Multi-tenancy | `eghil-tenancy` | 1,188 | 12 | `IMPLEMENTED_UNVERIFIED` |
| Jobs / queues | `eghil-jobs` | 6,424 | 80 | `IMPLEMENTED_UNVERIFIED` |
| Scheduling | `eghil-scheduler` | 2,640 | 41 | `IMPLEMENTED_UNVERIFIED` |
| Events | `eghil-events` | 1,222 | 16 | `IMPLEMENTED_UNVERIFIED` |
| Cache | `eghil-cache` | 2,231 | 33 | `IMPLEMENTED_UNVERIFIED` |
| Storage | `eghil-storage` | 1,186 | 13 | `IMPLEMENTED_UNVERIFIED` |
| Search | `eghil-search` | 651 | 6 | `IMPLEMENTED_UNVERIFIED` |
| Realtime | `eghil-realtime` | 731 | 9 | `IMPLEMENTED_UNVERIFIED` |
| Notifications | `eghil-notifications` | 2,612 | 23 | `IMPLEMENTED_UNVERIFIED` |
| Logging | `eghil-logging` | 4,141 | 32 | `IMPLEMENTED_UNVERIFIED` |
| Metrics | `eghil-metrics` | 798 | 14 | `IMPLEMENTED_UNVERIFIED` |
| Tracing | `eghil-tracing` | 221 | 4 | `IMPLEMENTED_UNVERIFIED` |
| Audit | `eghil-audit` | 146 | 2 | `IMPLEMENTED_UNVERIFIED` |
| WASM modules | `eghil-wasm` | 3,959 | 41 | `IMPLEMENTED_UNVERIFIED` |
| Runtime generations | `eghil-runtime-control` | 13,903 | 125 | `IMPLEMENTED_UNVERIFIED` |
| Configuration | `eghil-configuration` | 5,547 | 90 | `IMPLEMENTED_UNVERIFIED` |
| Feature flags | `eghil-feature-flags` | 865 | 10 | `IMPLEMENTED_UNVERIFIED` |
| Deployment | `eghil-deployment` | 8,339 | 79 | `IMPLEMENTED_UNVERIFIED` |
| Integrity / signing | `eghil-integrity` | 2,630 | 25 | `IMPLEMENTED_UNVERIFIED` |
| AI / MCP tooling | `eghil-mcp` | 120 | 3 | `IMPLEMENTED_UNVERIFIED` |
| Transactions | `eghil-transaction` | 324 | 8 | `IMPLEMENTED_UNVERIFIED` |

## What this classification does not say

`IMPLEMENTED_UNVERIFIED` is not a failing grade â€” it is an honest one. It
means the code exists and carries tests, and nobody has yet run those tests
against anything real. The gap between this and `IMPLEMENTED_VERIFIED` is
closed by qualification, not by more code.

