#!/usr/bin/env bash
# Reproducibility digest comparison for clean RC builds (Task 1.1.1-D / D3).
set -euo pipefail

DIR_A="${1:?usage: $0 <dir-a> <dir-b>}"
DIR_B="${2:?usage: $0 <dir-a> <dir-b>}"

fail=0
for bin_a in "$DIR_A"/*; do
  [[ -f "$bin_a" && -x "$bin_a" ]] || continue
  name="$(basename "$bin_a")"
  bin_b="$DIR_B/$name"
  if [[ ! -f "$bin_b" ]]; then
    echo "repro-digest [FAIL]: missing $bin_b" >&2
    fail=1
    continue
  fi
  hash_a="$(sha256sum "$bin_a" | awk '{print $1}')"
  hash_b="$(sha256sum "$bin_b" | awk '{print $1}')"
  if [[ "$hash_a" != "$hash_b" ]]; then
    echo "repro-digest [FAIL]: $name differs ($hash_a != $hash_b)" >&2
    fail=1
  else
    echo "repro-digest: OK $name ($hash_a)"
  fi
done

exit "$fail"

