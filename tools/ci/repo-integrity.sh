#!/usr/bin/env bash
# Repo integrity gate (GOV-01 / GOV-03):
# - .gitignore covers config/.env at rule line 10
# - config/.env, storage/framework, and *.log are never tracked
# - root xtask/ orphan is absent
# - reports commit count when HEAD exists
set -euo pipefail

REPO_ROOT="$(git rev-parse --show-toplevel)"
cd "$REPO_ROOT"

fail() {
  echo "repo-integrity [FAIL]: $*" >&2
  exit 1
}

# (i) .gitignore:10 covers config/.env
ignore_match="$(git check-ignore -v config/.env 2>/dev/null || true)"
if [[ -z "$ignore_match" ]]; then
  fail "config/.env is not ignored by .gitignore"
fi
if ! echo "$ignore_match" | grep -qE '^\.gitignore:10:'; then
  fail "expected .gitignore:10 to ignore config/.env, got: $ignore_match"
fi

# (ii) config/.env and storage/framework must have 0 tracked/staged files
tracked_sensitive="$(git ls-files --cached config/.env storage/framework | wc -l | tr -d ' ')"
if [[ "$tracked_sensitive" != "0" ]]; then
  git ls-files --cached config/.env storage/framework >&2
  fail "sensitive or runtime-storage path is tracked in git index"
fi

# (iii) no *.log tracked (guards storage/framework/telemetry/logs/app.jsonl etc.)
tracked_logs="$(git ls-files --cached '*.log' 'storage/**' | wc -l | tr -d ' ')"
if [[ "$tracked_logs" != "0" ]]; then
  git ls-files --cached '*.log' 'storage/**' >&2
  fail "log or storage file is tracked in git index"
fi

# (iv) legacy tooling/eghil-xtask must not exist (now canonical root xtask/)
if [[ -d "tooling/eghil-xtask" ]]; then
  fail "legacy tooling/eghil-xtask directory still exists (use canonical xtask/)"
fi

# (v) commit count check
if git rev-parse --verify HEAD >/dev/null 2>&1; then
  count="$(git rev-list --count HEAD)"
  echo "repo-integrity: OK (HEAD commits=$count, config/.env ignored at $ignore_match)"
else
  echo "repo-integrity: OK (no commits yet, config/.env ignored at $ignore_match)"
fi

