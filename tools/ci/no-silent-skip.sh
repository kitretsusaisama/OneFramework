#!/usr/bin/env bash
# No-silent-skip gate (TST-06 / MNC-P1-2 / T1-12):
# Live-gated test suites under adapters/*/tests/ may not silently `return;`
# when DATABASE_URL or EGHIL_REDIS_URL is unset.
set -euo pipefail

REPO_ROOT="$(git rev-parse --show-toplevel)"
cd "$REPO_ROOT"

hits=0
while IFS= read -r match; do
  echo "no-silent-skip [FAIL]: silent skip pattern found at $match" >&2
  hits=$((hits + 1))
done < <(grep -rnE '(DATABASE_URL|REDIS_URL).*skipping|eprintln!\(.*skipping' adapters/*/tests/*.rs 2>/dev/null || true)

if [[ "$hits" -gt 0 ]]; then
  echo "no-silent-skip: FAILED ($hits silent-skip site(s))" >&2
  exit 1
fi

echo "no-silent-skip: OK (0 silent-skip patterns in adapters/*/tests/)"

