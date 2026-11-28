#!/usr/bin/env bash
# Justfile recipe <-> documentation parity gate (GOV-04 / MNC-P0-5):
# Every `just <recipe>` mention in tracked markdown docs must match a recipe in justfile.
set -euo pipefail

REPO_ROOT="$(git rev-parse --show-toplevel)"
cd "$REPO_ROOT"

if command -v just >/dev/null 2>&1; then
  recipes="$(just --summary | tr ' ' '\n' | sort -u)"
else
  recipes="$(awk '/^[a-z][a-z0-9-]*([[:space:]]+[^:]*)?:/ { sub(/[: ].*/, ""); print }' justfile | sort -u)"
fi

if [[ -z "$recipes" ]]; then
  echo "just-recipes [FAIL]: no recipes found in justfile" >&2
  exit 1
fi

failures=0
while IFS= read -r match; do
  file="${match%%:*}"
  rest="${match#*:}"
  lineno="${rest%%:*}"
  tok="${rest#*:}"
  name="${tok#\`just }"
  if ! printf '%s\n' "$recipes" | grep -qx "$name"; then
    echo "just-recipes [FAIL]: $file:$lineno references unknown recipe 'just $name'" >&2
    failures=$((failures + 1))
  fi
done < <(git ls-files '*.md' | grep -vE '^docs/(plan|audits|research)/' | xargs -d '\n' grep -HnEo '`just [a-z][a-z0-9-]*' 2>/dev/null || true)

if [[ "$failures" -gt 0 ]]; then
  echo "just-recipes: FAILED ($failures unknown recipe reference(s))" >&2
  exit 1
fi

echo "just-recipes: OK ($(echo "$recipes" | wc -l | tr -d ' ') recipes verified against tracked markdown)"
