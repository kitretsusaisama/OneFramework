#!/usr/bin/env bash
# Secret scanner (GOV-01 / MNC-P0-1 / MNC-P0-2):
#   --staged : scan staged index entries (pre-commit hook)
#   --all    : scan all tracked files (CI / post-hoc audit)
set -euo pipefail

MODE="${1:---staged}"
REPO_ROOT="$(git rev-parse --show-toplevel)"
cd "$REPO_ROOT"

if [[ "$MODE" != "--staged" && "$MODE" != "--all" ]]; then
  echo "usage: $0 [--staged|--all]" >&2
  exit 2
fi

files=()
if [[ "$MODE" == "--staged" ]]; then
  while IFS= read -r -d '' f; do
    files+=("$f")
  done < <(git diff --cached --name-only --diff-filter=ACMR -z)
else
  while IFS= read -r -d '' f; do
    files+=("$f")
  done < <(git ls-files -z)
fi

hits=0

is_deny_path() {
  local p="$1"
  case "$p" in
    config/.env|.env) return 0 ;;
    .env.example|config/.env.example) return 1 ;;
    .env.*|config/.env.*) return 0 ;;
    *) return 1 ;;
  esac
}

scan_blob() {
  local f="$1"
  local content
  if [[ "$MODE" == "--staged" ]]; then
    content="$(git show ":$f" 2>/dev/null || true)"
  else
    [[ -f "$f" ]] || return 0
    content="$(cat "$f" 2>/dev/null || true)"
  fi
  [[ -z "$content" ]] && return 0

  # Skip binary files (NUL bytes)
  if printf '%s' "$content" | LC_ALL=C grep -q $'\x00' 2>/dev/null; then
    return 0
  fi

  # 1. Private key headers (exclude this script itself)
  if [[ "$f" != "tools/ci/secret-scan.sh" ]]; then
    if printf '%s\n' "$content" | grep -nE 'BEGIN ([A-Z0-9 ]+ )?PRIVATE KEY' >/dev/null 2>&1; then
      # Allow synthetic test fixtures that explicitly construct dummy PEM headers in test code if marked
      if [[ "$f" != *"/tests/"* && "$f" != *"_test.rs" ]]; then
        echo "secret-scan [HIT]: private key header in $f" >&2
        hits=$((hits + 1))
      fi
    fi
  fi

  # 2. AWS access key IDs
  if [[ "$f" != "tools/ci/secret-scan.sh" ]]; then
    if printf '%s\n' "$content" | grep -nE 'AKIA[0-9A-Z]{16}' >/dev/null 2>&1; then
      echo "secret-scan [HIT]: AWS AKIA key in $f" >&2
      hits=$((hits + 1))
    fi
  fi

  # 3. KEEL_APP_KEY= or KELSON_APP_KEY= with non-placeholder material
  while IFS= read -r line; do
    val="${line#*=}"
    val="${val%% *}"
    val="${val%\"}"
    val="${val#\"}"
    case "$val" in
      ""|"replace-with-"*|"base64:CHANGE_ME"*|"base64:dev-only"*|"base64:<"*|"<"*|"..."*) ;;
      *)
        if [[ "$f" != "tools/ci/secret-scan.sh" ]]; then
          echo "secret-scan [HIT]: non-placeholder APP_KEY assignment in $f" >&2
          hits=$((hits + 1))
        fi
        ;;
    esac
  done < <(printf '%s\n' "$content" | grep -E '^(export[[:space:]]+)?(KEEL|KELSON)_APP_KEY=[^[:space:]]+' || true)

  # 4. Raw base64: material >= 40 chars (excluding known placeholders and test vectors)
  while IFS= read -r bmatch; do
    case "$bmatch" in
      "base64:CHANGE_ME"*|"base64:dev-only"*) ;;
      *)
        if [[ "$f" != "tools/ci/secret-scan.sh" && "$f" != "docs/plan/"* ]]; then
          echo "secret-scan [HIT]: base64 secret-shaped literal in $f" >&2
          hits=$((hits + 1))
        fi
        ;;
    esac
  done < <(printf '%s\n' "$content" | grep -oE 'base64:[A-Za-z0-9+/]{40,}={0,2}' || true)
}

for f in "${files[@]}"; do
  if is_deny_path "$f"; then
    echo "secret-scan [HIT]: denied secret file path: $f" >&2
    hits=$((hits + 1))
  fi
  scan_blob "$f"
done

if [[ "$hits" -gt 0 ]]; then
  echo "secret-scan: FAILED ($hits hit(s) in $MODE mode)" >&2
  exit 1
fi

echo "secret-scan: OK ($MODE, ${#files[@]} file(s) scanned)"

