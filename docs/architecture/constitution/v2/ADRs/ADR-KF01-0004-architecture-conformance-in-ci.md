# ADR-KF01-0004: Architecture Conformance in CI

- **Status:** PROPOSED / NOT RATIFIED
- **Date:** 2026-11-19
- **Decision owners:** UNASSIGNED
- **Scope:** static architecture governance and evidence production

## Context

Cargo workspace resolution currently fails before normal Rust compilation because the declared `crates/build` package source is absent. Architecture governance must therefore be able to produce a pre-Cargo diagnostic report. It must also avoid claiming that a Python manifest scan proves Cargo's effective graph or runtime properties.

## Decision proposed

CI runs two independent levels:

1. **Pre-Cargo governance:** Python standard-library guard validates workspace/member/registry/dependency allowlists and produces JSON/DOT artifacts. It can diagnose missing local paths even when Cargo metadata cannot run.
2. **Cargo/Rust architecture conformance:** once workspace closure is repaired, run `cargo metadata --locked`, the Rust `eghil-analyzer`, architecture integration tests, feature/target checks and consumer tests.

A failure in either required layer blocks the corresponding gate. Artifact upload uses `always()` so reports survive a failed audit. A blocked Cargo job is not converted into a successful pre-Cargo result.

## Acceptance criteria

- CI runs the pre-Cargo guard on pull requests and pushes.
- CI uploads JSON findings and the dependency graph even when the guard exits non-zero.
- Unit tests cover missing members, missing path targets, unreviewed dependencies, duplicate ownership rows, exception approval gaps, graph cycles and unapproved owner/canonicality states.
- After KF-00, CI also runs Cargo metadata and the Rust topology analyzer.
- Reports include source fingerprint, tool versions and exact findings.
- No `continue-on-error` masks required architecture failures.
