#!/usr/bin/env bash
# Generate the canonical, deterministic CycloneDX SBOM from the locked graph.
# The xtask implementation is authoritative; this wrapper must fail closed.
set -euo pipefail

OUTPUT="${1:-sbom.cdx.json}"
WORKSPACE_ROOT="$(cd "$(dirname "$0")/.." && pwd)"

if ! command -v cargo >/dev/null 2>&1; then
  echo "generate-sbom: cargo is required; refusing to emit an incomplete SBOM" >&2
  exit 127
fi
if [[ ! -f "$WORKSPACE_ROOT/Cargo.lock" ]]; then
  echo "generate-sbom: Cargo.lock is missing" >&2
  exit 2
fi
VERSION="$(python3 - "$WORKSPACE_ROOT/Cargo.toml" <<'PY'
import pathlib, sys, tomllib
with pathlib.Path(sys.argv[1]).open('rb') as f:
    data = tomllib.load(f)
print(data.get('workspace', {}).get('package', {}).get('version', ''))
PY
)"
if [[ -z "$VERSION" ]]; then
  echo "generate-sbom: workspace.package.version is not declared" >&2
  exit 2
fi

cd "$WORKSPACE_ROOT"
cargo xtask sbom --lock "$WORKSPACE_ROOT/Cargo.lock" --version "$VERSION" --out "$OUTPUT"
cargo xtask sbom --lock "$WORKSPACE_ROOT/Cargo.lock" --version "$VERSION" --out "$OUTPUT" --verify
