#!/usr/bin/env bash
# Lockfile duplicate dependency gate (TST-12 / MNC-P1-11):
# Compares `cargo tree --duplicates --depth 0` against `deps-duplicates.toml`.
set -euo pipefail

REPO_ROOT="$(git rev-parse --show-toplevel)"
cd "$REPO_ROOT"

ALLOWLIST="deps-duplicates.toml"
[[ -f "$ALLOWLIST" ]] || { echo "duplicates-check [FAIL]: missing $ALLOWLIST" >&2; exit 1; }

allowed="$(grep -E '^\[allow\.' "$ALLOWLIST" | sed -E 's/^\[allow\.([^]]+)\]/\1/' | sort -u)"
actual="$(cargo tree --duplicates --depth 0 --prefix none | grep -E '^[a-zA-Z0-9_-]+ v' | awk '{print $1}' | sort -u)"

unallowlisted="$(comm -23 <(printf '%s\n' "$actual") <(printf '%s\n' "$allowed") || true)"
if [[ -n "$unallowlisted" ]]; then
  echo "duplicates-check [FAIL]: unallowlisted duplicate crates in Cargo.lock:" >&2
  echo "$unallowlisted" >&2
  exit 1
fi

echo "duplicates-check: OK ($(echo "$actual" | wc -l | tr -d ' ') duplicate crates, 0 unallowlisted)"

