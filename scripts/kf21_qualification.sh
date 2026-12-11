#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

python3 scripts/kf21_source_guard.py
python3 scripts/kf20_source_guard.py
python3 scripts/kf19_source_guard.py
python3 scripts/kf18_source_guard.py

if ! command -v cargo >/dev/null 2>&1; then
  echo "BLOCKED: cargo is required for KF21 native qualification" >&2
  exit 2
fi

cargo fmt --all -- --check
cargo check --locked -p eghil-contracts -p eghil-integrity -p eghil-runtime-control --features eghil-runtime-control/fleet-attestation-broker
cargo test --locked -p eghil-contracts
cargo test --locked -p eghil-runtime-control --features fleet-attestation-broker
cargo check --locked -p adapters --features postgres --all-targets
cargo check --locked -p adapters --features mysql --all-targets
cargo clippy --locked -p eghil-runtime-control --features fleet-attestation-broker --all-targets -- -D warnings
cargo clippy --locked -p adapters --features postgres --all-targets -- -D warnings
cargo clippy --locked -p adapters --features mysql --all-targets -- -D warnings

if [[ "${KF21_RUN_DB_TESTS:-0}" == "1" ]]; then
  : "${KF20_MIGRATIONS_POSTGRES_URL:?Set migration-owner PostgreSQL URL}"
  : "${DATABASE_URL:?Set eghil_platform PostgreSQL URL}"
  : "${KF20_TRUST_DATABASE_URL:?Set eghil_trust_verifier PostgreSQL URL}"
  : "${KF20_MIGRATIONS_MYSQL_URL:?Set MySQL migration-admin URL}"
  : "${MYSQL_URL:?Set eghil_platform MySQL URL}"
  : "${KF20_TRUST_MYSQL_URL:?Set eghil_trust_verifier MySQL URL}"
  cargo test --locked -p adapters --features postgres --test kf20_fleet_trust_tests -- --ignored
  cargo test --locked -p adapters --features mysql --test kf20_fleet_trust_tests -- --ignored
else
  echo "SKIP: live PostgreSQL/MySQL qualification (set KF21_RUN_DB_TESTS=1 with disposable DBs)"
fi
