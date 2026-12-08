---
doc_id: KELSON-GOV-022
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
| HTTP routing | `keel-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| HTTP middleware | `keel-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| CSRF protection | `keel-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| Sessions | `keel-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| Encrypted cookies | `keel-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| Flash messages | `keel-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| Signed URLs | `keel-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| File uploads | `keel-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| API resources | `keel-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| JWT | `keel-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| Pagination | `keel-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| Security headers | `keel-http` | 11,214 | 226 | `IMPLEMENTED_UNVERIFIED` |
| Query builder | `keel-query` | 5,827 | 87 | `IMPLEMENTED_UNVERIFIED` |
| ORM models | `keel-entities` | 14,054 | 156 | `IMPLEMENTED_UNVERIFIED` |
| ORM relationships | `keel-entities` | 14,054 | 156 | `IMPLEMENTED_UNVERIFIED` |
| Soft deletes | `keel-entities` | 14,054 | 156 | `IMPLEMENTED_UNVERIFIED` |
| Attribute casts | `keel-entities` | 14,054 | 156 | `IMPLEMENTED_UNVERIFIED` |
| Route model binding | `keel-entities` | 14,054 | 156 | `IMPLEMENTED_UNVERIFIED` |
| Template engine | `keel-views` | 8,879 | 121 | `IMPLEMENTED_UNVERIFIED` |
| Template linting | `keel-views` | 8,879 | 121 | `IMPLEMENTED_UNVERIFIED` |
| Reactive components | `keel-views` | 8,879 | 121 | `IMPLEMENTED_UNVERIFIED` |
| Validation | `keel-validation` | 5,639 | 54 | `IMPLEMENTED_UNVERIFIED` |
| Identity | `keel-identity` | 1,734 | 17 | `IMPLEMENTED_UNVERIFIED` |
| Policies / gates | `keel-policies` | 941 | 13 | `IMPLEMENTED_UNVERIFIED` |
| Scopes / abilities | `keel-scopes` | 419 | 12 | `IMPLEMENTED_UNVERIFIED` |
| Elevation | `keel-elevation` | 485 | 12 | `IMPLEMENTED_UNVERIFIED` |
| Multi-tenancy | `keel-tenancy` | 1,188 | 12 | `IMPLEMENTED_UNVERIFIED` |
| Jobs / queues | `keel-jobs` | 6,424 | 80 | `IMPLEMENTED_UNVERIFIED` |
| Scheduling | `keel-scheduler` | 2,640 | 41 | `IMPLEMENTED_UNVERIFIED` |
| Events | `keel-events` | 1,222 | 16 | `IMPLEMENTED_UNVERIFIED` |
| Cache | `keel-cache` | 2,231 | 33 | `IMPLEMENTED_UNVERIFIED` |
| Storage | `keel-storage` | 1,186 | 13 | `IMPLEMENTED_UNVERIFIED` |
| Search | `keel-search` | 651 | 6 | `IMPLEMENTED_UNVERIFIED` |
| Realtime | `keel-realtime` | 731 | 9 | `IMPLEMENTED_UNVERIFIED` |
| Notifications | `keel-notifications` | 2,612 | 23 | `IMPLEMENTED_UNVERIFIED` |
| Logging | `keel-logging` | 4,141 | 32 | `IMPLEMENTED_UNVERIFIED` |
| Metrics | `keel-metrics` | 798 | 14 | `IMPLEMENTED_UNVERIFIED` |
| Tracing | `keel-tracing` | 221 | 4 | `IMPLEMENTED_UNVERIFIED` |
| Audit | `keel-audit` | 146 | 2 | `IMPLEMENTED_UNVERIFIED` |
| WASM modules | `keel-wasm` | 3,959 | 41 | `IMPLEMENTED_UNVERIFIED` |
| Runtime generations | `keel-runtime-control` | 13,903 | 125 | `IMPLEMENTED_UNVERIFIED` |
| Configuration | `keel-configuration` | 5,547 | 90 | `IMPLEMENTED_UNVERIFIED` |
| Feature flags | `keel-feature-flags` | 865 | 10 | `IMPLEMENTED_UNVERIFIED` |
| Deployment | `keel-deployment` | 8,339 | 79 | `IMPLEMENTED_UNVERIFIED` |
| Integrity / signing | `keel-integrity` | 2,630 | 25 | `IMPLEMENTED_UNVERIFIED` |
| AI / MCP tooling | `keel-mcp` | 120 | 3 | `IMPLEMENTED_UNVERIFIED` |
| Transactions | `keel-transaction` | 324 | 8 | `IMPLEMENTED_UNVERIFIED` |

## What this classification does not say

`IMPLEMENTED_UNVERIFIED` is not a failing grade â€” it is an honest one. It
means the code exists and carries tests, and nobody has yet run those tests
against anything real. The gap between this and `IMPLEMENTED_VERIFIED` is
closed by qualification, not by more code.

