#!/usr/bin/env bash
set -Eeuo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# Pre-Cargo checks run independently so diagnostics survive a broken workspace.
set +e
python scripts/kf00_repo_audit.py --report target/kf00/repository-audit.json
kf00_status=$?
python scripts/kf01_architecture_guard.py \
  --report target/kf01/architecture-report.json \
  --dot target/kf01/dependency-graph.dot
kf01_status=$?
python -m unittest discover -s scripts/tests -v
unit_status=$?
set -e

if (( kf00_status != 0 )); then
  echo "KF-01 blocked by KF-00 repository integrity (exit ${kf00_status})." >&2
  exit "$kf00_status"
fi
if (( kf01_status != 0 )); then
  echo "KF-01 architecture governance has unresolved blockers (exit ${kf01_status})." >&2
  exit "$kf01_status"
fi
if (( unit_status != 0 )); then
  exit "$unit_status"
fi

cargo metadata --locked --format-version 1 > target/kf01/cargo-metadata.json
cargo test -p eghil-analyzer -p eghil-arch-validation --locked
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked
cargo test --workspace --all-features --locked
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
