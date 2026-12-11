---
doc_id: EGHIL-GOV-020
title: Executive Summary: Repository Forensic Audit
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

# Executive Summary: Repository Forensic Audit

Measured from source at commit `f6296b7b3`, not from documentation.

Every figure below is computed by `tools/audit/repo_audit.py`. Nothing is
carried over from a README, a plan, or a prior audit.

## The repository in one table

| Measure | Value |
|---|---:|
| Workspace members declared in `Cargo.toml` | 79 |
| Packages measured on disk | 90 |
| Packages inside the root workspace | 79 |
| Packages **outside** the root workspace | 11 |
| Rust files | 1,180 |
| Rust lines | 421,367 |
| of which inside the root workspace | 412,506 |
| of which outside it | 8,861 |
| `#[test]` / `#[tokio::test]` functions | 3,981 |
| Test functions indexed with file and line | 3,081 |

### By package family

| Family | Crates |
|---|---:|
| `platform/` | 58 |
| `examples/` | 10 |
| `crates/` | 9 |
| `other/` | 7 |
| `tooling/` | 5 |
| `framework/` | 1 |

### The 11 packages that `cargo check --workspace` does not compile

A package on disk is not necessarily a root-workspace member. These declare
their own `[workspace]`, or are excluded from the root closure:

| Package | Lines | Tests | Why outside |
|---|---:|---:|---|
| `conformance/sdk-fixture` | 2,313 | 20 | declares its own `[workspace]` |
| `examples/multi-tenant-saas` | 1,754 | 10 | declares its own `[workspace]` |
| `examples/app-appointments` | 1,437 | 20 | excluded from the root closure |
| `examples/app-orders` | 1,050 | 14 | declares its own `[workspace]` |
| `examples/app-oauth2` | 776 | 0 | excluded from the root closure |
| `examples/eghil-example-reference` | 548 | 2 | excluded from the root closure |
| `examples/app-counter` | 484 | 7 | excluded from the root closure |
| `examples/eghil-example-minimal` | 299 | 1 | excluded from the root closure |
| `examples/app-echo` | 96 | 3 | excluded from the root closure |
| `conformance/host-fixture` | 76 | 0 | declares its own `[workspace]` |
| `conformance/upgrade-fixture` | 28 | 1 | declares its own `[workspace]` |

**This is a real verification gap.** The workspace build that was recorded as
passing does not cover these packages. Three of them are conformance fixtures â€”
precisely the harnesses that exist to prove out-of-tree consumers work â€” and the
WASM modules are the framework's headline extension mechanism. They must be
built and tested by their own lanes.

## The four findings that matter

**1. The code is real.** 421,367 lines across 1,180 files and
90 crates. This is not scaffolding: `eghil-runtime-control` alone is
13,903 lines with 125 tests.

**2. Nothing operational is verified.** No database has been qualified, no
release has been produced, and until the first recorded run no build existed.
See `09-build-and-ci-audit.md` and `11-release-audit.md`.

**3. The documentation has no single authority.** 11 competing families, 241 documents.
See `12-documentation-audit.md`.

**4. Features exist that no developer can reach.** The framework surface is
laravel-class in source and unexposed in practice: the CLI and all 15
`make:*` generators have never been executed.

## Honest classification of this audit

| Claim | Term |
|---|---|
| Figures above | `STATIC_PASS` â€” computed, reproducible by re-running the tool |
| Feature statuses | `SOURCE_PRESENT` â€” derived from symbol and test presence, not from execution |
| Anything about runtime behaviour | `NOT_RUN` |

## Reproducing

```bash
python tools/audit/repo_audit.py
```

