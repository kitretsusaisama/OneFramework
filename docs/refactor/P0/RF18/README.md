# RF18 — CI, Qualification and Release Operations

**Status:** qualification workflow sources exist; current source changes are not compiled or run here.

## Existing workflow evidence

`.github/workflows/` contains KF00 integrity, KF02 contract, KF15 release gates, KF20 production qualification, KF21 native evidence and KF22 TPM2 qualification workflows. The newer native evidence workflow provisions PostgreSQL 16 and MySQL 8, installs pinned Rust 1.92.0, runs format/check/test/clippy commands, and invokes live database tests. KF22 installs software TPM tooling and runs TPM quote/enrollment qualification.

## Current local limit

This archive has no `.git` metadata, Cargo, rustc or rustfmt. The RF10 Rust edits are therefore source changes with authored tests, not compiler-verified changes. No GitHub workflow has been triggered by this archive; workflow YAML presence is not evidence that the workflow is green.

## Required gates

- pinned toolchain and locked dependency graph;
- metadata, format, all-target/all-feature compile, tests, clippy and dependency/surface analyzers;
- migration smoke and behavioral qualification against each supported database;
- property/state-machine, concurrency, crash injection, chaos, load and soak tests;
- signed artifact, SBOM, provenance and release manifest verification;
- deployment health/readiness gate, rollback and recovery rehearsal;
- commit-bound source fingerprint and immutable CI result attestation.

## Acceptance

The release pipeline must refuse a release on any missing proof, failed test, unapproved exception, source/evidence fingerprint mismatch, unsafe migration or incomplete rollback plan. A green static Python guard is not sufficient for Rust or production claims.
