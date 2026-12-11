#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

python3 scripts/kf20_source_guard.py
python3 scripts/kf19_source_guard.py
python3 scripts/kf18_source_guard.py
python3 -m py_compile scripts/kf20_source_guard.py

if ! command -v cargo >/dev/null 2>&1; then
  echo "ERROR: cargo is unavailable; source guards passed but native qualification cannot run here." >&2
  exit 2
fi

cargo fmt --all
cargo fmt --all -- --check
cargo check --locked -p eghil-contracts -p eghil-integrity -p eghil-runtime-control --features eghil-runtime-control/fleet-trust-enforcement
cargo test --locked -p eghil-contracts
cargo test --locked -p eghil-runtime-control --features fleet-trust-enforcement
cargo check --locked -p adapters --features postgres --all-targets
cargo check --locked -p adapters --features mysql --all-targets
cargo clippy --locked -p adapters --features postgres --all-targets -- -D warnings
cargo clippy --locked -p adapters --features mysql --all-targets -- -D warnings

if [[ "${KF20_RUN_DB_TESTS:-0}" == "1" ]]; then
  : "${KF20_MIGRATIONS_POSTGRES_URL:?Set migration-owner URL for an isolated PostgreSQL database}"
  : "${DATABASE_URL:?Set DATABASE_URL to the restricted eghil_platform PostgreSQL principal}"
  : "${KF20_TRUST_DATABASE_URL:?Set verifier URL to eghil_trust_verifier on PostgreSQL}"
  cargo test --locked -p adapters --features postgres --test kf20_fleet_trust_tests -- --ignored
  : "${KF20_MIGRATIONS_MYSQL_URL:?Set migration-admin URL for an isolated MySQL database}"
  : "${MYSQL_URL:?Set MYSQL_URL to the restricted eghil_platform MySQL principal}"
  : "${KF20_TRUST_MYSQL_URL:?Set verifier URL to eghil_trust_verifier on MySQL}"
  cargo test --locked -p adapters --features mysql --test kf20_fleet_trust_tests -- --ignored
fi
