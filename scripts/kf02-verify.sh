#!/usr/bin/env bash
set -Eeuo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
mkdir -p target/kf02

set +e
python scripts/kf00_repo_audit.py --report target/kf02/kf00-repository-audit.json
kf00_status=$?
python scripts/kf01_architecture_guard.py --report target/kf02/kf01-architecture-report.json --dot target/kf02/kf01-dependency-graph.dot
kf01_status=$?
python scripts/kf02_contract_guard.py --report target/kf02/contract-report.json
kf02_status=$?
python -m py_compile scripts/kf02_contract_guard.py scripts/tests/test_kf02_contract_guard.py
compile_status=$?
python -m unittest discover -s scripts/tests -v
unit_status=$?
set -e

if (( compile_status != 0 || unit_status != 0 )); then
  echo "KF-02 static regression checks failed." >&2
  exit 2
fi
if (( kf00_status != 0 || kf01_status != 0 || kf02_status != 0 )); then
  echo "KF-02 remains blocked: inspect target/kf02 reports. No Cargo success is claimed." >&2
  exit 1
fi
if ! command -v cargo >/dev/null 2>&1 || ! command -v rustc >/dev/null 2>&1; then
  echo "Rust toolchain unavailable: Cargo compile/test/Clippy were not run." >&2
  exit 2
fi
cargo fmt --all -- --check
cargo test -p kernel -p eghil-core -p runtime -p testkit --all-targets --locked
