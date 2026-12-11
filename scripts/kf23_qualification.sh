#!/usr/bin/env bash
# Reproducible Rust-only qualification gate for the KF23 source candidate.
# External HSM/KMS, TPM, databases, Vault, object store and gateway drills are
# separate prerequisites and are deliberately not represented as passing here.
set -Eeuo pipefail

EXPECTED_RUST="1.92.0"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if ! command -v cargo >/dev/null 2>&1 || ! command -v rustc >/dev/null 2>&1; then
  echo "BLOCKED: cargo and rustc are required; install the pinned Rust ${EXPECTED_RUST} toolchain." >&2
  exit 2
fi

ACTUAL_RUST="$(rustc --version | awk '{print $2}')"
if [[ "$ACTUAL_RUST" != "$EXPECTED_RUST" ]]; then
  echo "BLOCKED: expected Rust ${EXPECTED_RUST}, found ${ACTUAL_RUST}." >&2
  exit 2
fi

printf '\n== Formatting ==\n'
cargo fmt --all -- --check

printf '\n== KF23 targeted package tests ==\n'
cargo test --locked -p eghil-integrity
cargo test --locked -p release
cargo test --locked -p runtime --features http
cargo check --locked -p eghil-runtime-control --features encrypted-artifacts --all-targets
cargo test --locked -p eghil-runtime-control --features encrypted-artifacts
cargo clippy --locked -p eghil-runtime-control --features encrypted-artifacts --all-targets -- -D warnings
cargo check --locked -p eghil-runtime-control --features key-agent-server --all-targets
cargo test --locked -p eghil-runtime-control --features key-agent-server
cargo clippy --locked -p eghil-runtime-control --features key-agent-server --all-targets -- -D warnings
cargo test --locked -p eghil-configuration
cargo test --locked -p eghil-storage
cargo check --locked -p adapters --features kf23-key-agent-postgres --all-targets
cargo check --locked -p adapters --features kf23-key-agent-mysql --all-targets

printf '\n== Full workspace tests ==\n'
cargo test --locked --workspace

printf '\n== Clippy ==\n'
cargo clippy --locked --workspace --all-targets -- -D warnings

printf '\nPASS: Rust-only KF23 source qualification completed.\n'
printf 'NOTE: This does not qualify external HSM/KMS, physical TPM, PostgreSQL/MySQL, Vault, object storage, gateway, load, chaos, penetration, or disaster-recovery requirements.\n'

if [[ "${KF23_RUN_DB_TESTS:-0}" == "1" ]]; then
  : "${KF20_MIGRATIONS_POSTGRES_URL:?Set isolated PostgreSQL migration-owner URL}"
  : "${DATABASE_URL:?Set eghil_platform PostgreSQL URL}"
  : "${KF20_TRUST_DATABASE_URL:?Set eghil_trust_verifier PostgreSQL URL}"
  : "${KF23_KEY_AGENT_POSTGRES_URL:?Set eghil_key_agent PostgreSQL URL}"
  cargo test --locked -p adapters --features kf23-key-agent-postgres --test kf20_fleet_trust_tests -- --ignored
  : "${KF20_MIGRATIONS_MYSQL_URL:?Set isolated MySQL migration-admin URL}"
  : "${MYSQL_URL:?Set eghil_platform MySQL URL}"
  : "${KF20_TRUST_MYSQL_URL:?Set eghil_trust_verifier MySQL URL}"
  : "${KF23_KEY_AGENT_MYSQL_URL:?Set eghil_key_agent MySQL URL}"
  : "${KF23_KEY_AGENT_MYSQL_PASSWORD:?Set MySQL key-agent password for isolated test DB}"
  cargo test --locked -p adapters --features kf23-key-agent-mysql --test kf20_fleet_trust_tests -- --ignored
else
  echo "SKIP: PostgreSQL/MySQL adversarial DB tests (set KF23_RUN_DB_TESTS=1 with isolated DBs)"
fi
