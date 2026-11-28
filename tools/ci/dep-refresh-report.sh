#!/usr/bin/env bash
# Nightly dependency refresh report helper (Task 1.1.1-D / 1.2.8).
set -euo pipefail

INPUT="${1:-/tmp/update.txt}"
if [[ ! -f "$INPUT" ]]; then
  echo "dep-refresh-report: no update file at $INPUT"
  exit 0
fi

echo "=== Dependency Refresh Summary ==="
grep -E 'Updating|Adding|Removing' "$INPUT" || echo "No pending updates."

