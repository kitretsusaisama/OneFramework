#!/usr/bin/env bash
# Workflow lint gate (TST-01 / TST-02 / MNC-P1-2a):
#   (i)   No working-directory pointing outside the repo or containing 'medicare-'
#   (ii)  Every -p <pkg> token in .github/workflows/*.yml exists in cargo metadata
#   (iii) No stale package names (kelson-analyzer, kelson-postgres, kelson-observability, kelson-mod-ci-probe) or `cargo run -p xtask`
set -euo pipefail

REPO_ROOT="$(git rev-parse --show-toplevel)"
cd "$REPO_ROOT"

WF_DIR=".github/workflows"
[[ -d "$WF_DIR" ]] || { echo "workflow-lint [FAIL]: missing $WF_DIR" >&2; exit 1; }

fail=0

# (i) Forbidden working-directory values
while IFS= read -r match; do
  echo "workflow-lint [FAIL]: forbidden working-directory in $match" >&2
  fail=1
done < <(grep -rnE 'working-directory:[[:space:]]*.*(medicare-|\.\.)' "$WF_DIR" || true)

# (iii) Stale package tokens and legacy xtask invocation
while IFS= read -r match; do
  echo "workflow-lint [FAIL]: stale package/command token in $match" >&2
  fail=1
done < <(grep -rnE '(kelson-analyzer|kelson-postgres|kelson-observability|kelson-mod-ci-probe|cargo run -p xtask)' "$WF_DIR" || true)

# (ii) Every -p <pkg> flag in workflows must resolve in cargo metadata
pkgs="$(cargo metadata --no-deps --format-version 1 | python -c 'import sys,json; print("\n".join(p["name"] for p in json.load(sys.stdin)["packages"]))' 2>/dev/null || \
        grep -E '^name = "' platform/*/Cargo.toml adapters/*/Cargo.toml tooling/*/Cargo.toml examples/*/Cargo.toml automation/*/Cargo.toml framework/*/Cargo.toml | sed -E 's/.*name = "([^"]+)".*/\1/' | sort -u)"

while IFS= read -r wf; do
  while IFS= read -r pkg; do
    if ! printf '%s\n' "$pkgs" | grep -qx "$pkg"; then
      echo "workflow-lint [FAIL]: $wf references unknown package '-p $pkg'" >&2
      fail=1
    fi
  done < <(grep -oE ' -p [a-zA-Z0-9_-]+' "$wf" | awk '{print $2}' | sort -u || true)
done < <(ls "$WF_DIR"/*.yml)

if [[ "$fail" -ne 0 ]]; then
  exit 1
fi

echo "workflow-lint: OK ($(ls "$WF_DIR"/*.yml | wc -l | tr -d ' ') workflows verified)"

