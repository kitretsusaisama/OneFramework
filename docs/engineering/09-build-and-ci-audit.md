---
doc_id: EGHIL-GOV-024
title: Build and CI Audit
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

# Build and CI Audit

## What CI executes

### `kf00-integrity.yml`

- Steps: 17
- Runners: ${{, ubuntu-latest
- Cargo commands:
  - `cargo check --workspace --all-targets --locked`
  - `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`
  - `cargo fmt --all -- --check`
  - `cargo metadata --locked --format-version 1`
  - `cargo test --workspace --all-features --locked`

### `kf02-contracts.yml`

- Steps: 4
- Runners: ${{
- Cargo commands:

### `kf15-release-gates.yml`

- Steps: 9
- Runners: ubuntu-latest
- Cargo commands:
  - `cargo check --locked -p release -p eghil-integrity -p eghil-deployment --all-targets`
  - `cargo clippy --locked -p release -p eghil-integrity -p eghil-deployment --all-targets -- -D warnings`
  - `cargo fmt --all -- --check`
  - `cargo test --locked -p release -p eghil-integrity -p eghil-deployment --all-targets`

### `kf20-production-qualification.yml`

- Steps: 21
- Runners: ubuntu-latest
- Cargo commands:
  - `cargo check --locked -p adapters --features kf23-key-agent-mysql --all-targets`
  - `cargo check --locked -p adapters --features kf23-key-agent-postgres --all-targets`
  - `cargo check --locked -p eghil-contracts -p eghil-integrity -p eghil-runtime-control --features eghil-runtime-control/fleet-trust-enforcement`
  - `cargo check --locked -p eghil-runtime-control --features encrypted-artifacts --all-targets`
  - `cargo check --locked -p eghil-runtime-control --features key-agent-server --all-targets`
  - `cargo clippy --locked -p adapters --features kf23-key-agent-mysql --all-targets -- -D warnings`
  - `cargo clippy --locked -p adapters --features kf23-key-agent-postgres --all-targets -- -D warnings`
  - `cargo clippy --locked -p eghil-runtime-control --features encrypted-artifacts --all-targets -- -D warnings`
  - `cargo clippy --locked -p eghil-runtime-control --features key-agent-server --all-targets -- -D warnings`
  - `cargo fmt --all -- --check`
  - `cargo test --locked -p adapters --features kf23-key-agent-mysql --test kf20_fleet_trust_tests -- --ignored`
  - `cargo test --locked -p adapters --features kf23-key-agent-postgres --test kf20_fleet_trust_tests -- --ignored`

### `kf21-native-evidence-qualification.yml`

- Steps: 15
- Runners: ubuntu-latest
- Cargo commands:
  - `cargo check --locked -p adapters --features kf23-key-agent-mysql --all-targets`
  - `cargo check --locked -p adapters --features kf23-key-agent-postgres --all-targets`
  - `cargo check --locked -p eghil-contracts -p eghil-integrity -p eghil-runtime-control --features eghil-runtime-control/fleet-attestation-broker`
  - `cargo clippy --locked -p adapters --features kf23-key-agent-mysql --all-targets -- -D warnings`
  - `cargo clippy --locked -p adapters --features kf23-key-agent-postgres --all-targets -- -D warnings`
  - `cargo clippy --locked -p eghil-runtime-control --features fleet-attestation-broker --all-targets -- -D warnings`
  - `cargo fmt --all -- --check`
  - `cargo test --locked -p adapters --features kf23-key-agent-mysql --test kf20_fleet_trust_tests -- --ignored`
  - `cargo test --locked -p adapters --features kf23-key-agent-postgres --test kf20_fleet_trust_tests -- --ignored`
  - `cargo test --locked -p eghil-contracts`
  - `cargo test --locked -p eghil-runtime-control --features fleet-attestation-broker`

### `kf22-tpm2-qualification.yml`

- Steps: 19
- Runners: ubuntu-latest
- Cargo commands:
  - `cargo check --locked -p eghil-runtime-control --features fleet-attestation-tpm2 --all-targets`
  - `cargo clippy --locked -p eghil-runtime-control --features fleet-attestation-tpm2 --all-targets -- -D warnings`
  - `cargo fmt --all -- --check`
  - `cargo test --locked -p eghil-runtime-control --features fleet-attestation-tpm2`

## Gates CI never invokes

These gates are written, tested in some cases, and **called by no workflow**.
A gate that never runs cannot fail, which means it protects nothing.

| Gate | Invocations in CI |
|---|---:|
| `claims` | 0 |
| `classes` | 0 |
| `dep-rules` | 0 |
| `dist` | 0 |
| `docs-test` | 0 |
| `fuse` | 0 |
| `gates` | 0 |
| `graph-coverage` | 0 |
| `migration-pairs` | 0 |
| `msrv-check` | 0 |
| `rls-sync` | 0 |
| `surface` | 0 |
| `unsafe-inventory` | 0 |
| `wasm-sync` | 0 |
| `zero-build-trace` | 0 |

## Consequence

CI runs a competent Rust pipeline: `check --all-targets`, `test --all-features`,
clippy and fmt across a 3-OS matrix. What it does not do is exercise the
framework-specific gates â€” fusion determinism, API surface drift, documentation
corpus, unsafe inventory, migration pairing, RLS coverage. Those regressions
would land silently.

