---
doc_id: EGHIL-GOV-023
title: Test Coverage Audit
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

# Test Coverage Audit

3,981 test functions across 1,180 Rust files.

## The distinction that matters

| Measure | Value | Meaning |
|---|---:|---|
| Test functions written | 3,981 | `SOURCE_PRESENT` |
| Test functions indexed | 3,081 | parseable, with file and line |
| Tests executed at a commit | see `build-evidence.md` | `UNIT_PASS` for those that pass |
| Tests run against a real database | 0 | `NOT_RUN` |
| Conformance suites executed | 0 | `NOT_RUN` |
| Load / soak / chaos runs | 0 | `NOT_RUN` |

## Test density by crate (top 25)

| Crate | Lines | Tests | Tests per kloc |
|---|---:|---:|---:|
| `eghil-scopes` | 419 | 12 | 28.6 |
| `eghil-elevation` | 485 | 12 | 24.7 |
| `eghil-transaction` | 324 | 8 | 24.7 |
| `eghil-testkit` | 4,229 | 99 | 23.4 |
| `eghil-tokens` | 1,486 | 32 | 21.5 |
| `eghil-http` | 11,214 | 226 | 20.2 |
| `eghil-sessions` | 861 | 17 | 19.7 |
| `eghil-core` | 4,855 | 90 | 18.5 |
| `eghil-tracing` | 221 | 4 | 18.1 |
| `eghil-metrics` | 798 | 14 | 17.5 |
| `eghil-lifecycle` | 1,765 | 30 | 17.0 |
| `eghil-context` | 2,379 | 40 | 16.8 |
| `eghil-registry` | 7,936 | 132 | 16.6 |
| `eghil-configuration` | 5,547 | 90 | 16.2 |
| `eghil-application-host` | 642 | 10 | 15.6 |
| `eghil-scheduler` | 2,640 | 41 | 15.5 |
| `eghil-query` | 5,827 | 87 | 14.9 |
| `eghil-cache` | 2,231 | 33 | 14.8 |
| `eghil-runtime-data-plane` | 959 | 14 | 14.6 |
| `app-counter` | 484 | 7 | 14.5 |

## Crates with no tests

| Crate | Lines | Note |
|---|---:|---|
| `app-oauth2` | 776 | no `#[test]` functions |
| `eghil-repo-oauth2` | 369 | no `#[test]` functions |
| `eghil-module-marker` | 187 | no `#[test]` functions |
| `eghil-host-fixture` | 76 | no `#[test]` functions |

A crate with no tests is not proven broken; it is unproven. Both are recorded
as `IMPLEMENTED_UNVERIFIED` at best.

