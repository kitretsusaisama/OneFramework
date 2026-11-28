#!/usr/bin/env bash
# ADR index completeness & status/evidence gate (GOV-06 / MNC-P0-7):
# - specs/ADR/[0-9][0-9][0-9][0-9]-*.md file set == specs/ADR/README.md index rows
# - Every `implemented` row in specs/ADR/README.md has a non-empty Evidence cell
set -euo pipefail

REPO_ROOT="$(git rev-parse --show-toplevel)"
cd "$REPO_ROOT"

INDEX="specs/ADR/README.md"
[[ -f "$INDEX" ]] || { echo "adr-index [FAIL]: missing $INDEX" >&2; exit 1; }

disk_adrs="$(ls specs/ADR/[0-9][0-9][0-9][0-9]-*.md | xargs -n1 basename | sort -u)"
index_adrs="$(grep -oE '[0-9]{4}-[a-z0-9-]+\.md' "$INDEX" | sort -u)"

missing_from_index="$(comm -23 <(printf '%s\n' "$disk_adrs") <(printf '%s\n' "$index_adrs") || true)"
missing_from_disk="$(comm -13 <(printf '%s\n' "$disk_adrs") <(printf '%s\n' "$index_adrs") || true)"

fail=0
if [[ -n "$missing_from_index" ]]; then
  echo "adr-index [FAIL]: ADRs on disk not listed in $INDEX:" >&2
  echo "$missing_from_index" >&2
  fail=1
fi
if [[ -n "$missing_from_disk" ]]; then
  echo "adr-index [FAIL]: ADRs in $INDEX not found on disk:" >&2
  echo "$missing_from_disk" >&2
  fail=1
fi

# Check that every table row with Status == implemented has a non-empty Evidence cell
bad_evidence="$(awk -F'|' '
  /^\| *[0-9]{4}-/ {
    status = $5; gsub(/^[ \t]+|[ \t]+$/, "", status);
    evidence = $6; gsub(/^[ \t]+|[ \t]+$/, "", evidence);
    if (status == "implemented" && (evidence == "" || evidence == "-" || evidence == "TBD")) {
      print $2 " (status=" status ", empty evidence)"
    }
  }
' "$INDEX")"

if [[ -n "$bad_evidence" ]]; then
  echo "adr-index [FAIL]: implemented ADR rows missing Evidence:" >&2
  echo "$bad_evidence" >&2
  fail=1
fi

if [[ "$fail" -ne 0 ]]; then
  exit 1
fi

echo "adr-index: OK ($(echo "$disk_adrs" | wc -l | tr -d ' ') ADRs indexed with status & evidence)"

