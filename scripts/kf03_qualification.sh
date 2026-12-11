#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MODE="${1:-source}"
cd "$ROOT"

if [[ "$MODE" != "source" && "$MODE" != "native" ]]; then
  echo "usage: $0 [source|native]" >&2
  exit 2
fi

python -m py_compile \
  scripts/kf02_contract_guard.py \
  scripts/kf03_lease_guard.py \
  scripts/tests/test_kf02_contract_guard.py \
  scripts/tests/test_kf03_lease_guard.py
python -m unittest discover -s scripts/tests -p 'test_*.py' -v

set +e
python scripts/kf02_contract_guard.py --root . --report target/kf03/kf02-contract-report.json
KF02_STATUS=$?
set -e
if [[ "$KF02_STATUS" -ne 1 ]]; then
  echo "expected the registered KF-02 blocker (exit 1), received $KF02_STATUS" >&2
  exit 1
fi
python - <<'PY'
import json
from pathlib import Path
report = json.loads(Path('target/kf03/kf02-contract-report.json').read_text())
blockers = {row['code'] for row in report['findings'] if row['severity'] == 'BLOCKER'}
if blockers != {'KF02-BLD-001'}:
    raise SystemExit(f'unexpected KF-02 blockers: {sorted(blockers)}')
print('KF-02 remains blocked only by missing crates/build:', sorted(blockers))
PY

python scripts/kf03_lease_guard.py --root . --report target/kf03/kf03-contract-report.json
python - <<'PY'
import json
from pathlib import Path
report = json.loads(Path('target/kf03/kf03-contract-report.json').read_text())
if report['status'] != 'IN_PROGRESS' or report['summary']['blockers'] != 0:
    raise SystemExit('KF-03 source contract guard is not clean')
print('KF-03 source contracts present; phase remains IN_PROGRESS')
PY

if [[ "$MODE" == "source" ]]; then
  echo "SOURCE-ONLY: Python/static guards passed. Rust and database validation were not run."
  exit 0
fi

for tool in cargo rustc rustfmt; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "missing required native tool: $tool" >&2
    exit 2
  fi
done
if [[ ! -f crates/build/Cargo.toml ]]; then
  echo "missing crates/build/Cargo.toml; restore the real workspace package before native validation" >&2
  exit 2
fi

cargo fmt --all -- --check
cargo test -p eghil-context -p eghil-engine -p eghil-jobs --all-targets
cargo clippy -p eghil-context -p eghil-engine -p eghil-jobs --all-targets -- -D warnings
cargo test -p adapters --no-default-features --features postgres,mysql --lib --tests

echo "NATIVE TARGETED: Rust checks passed. Live PostgreSQL/MySQL race qualification remains a separate CONT-04 gate."
