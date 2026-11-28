#!/usr/bin/env bash
# run-tests.sh — Run the full test suite in all 3 clippy states
set -euo pipefail

cd "$(dirname "$0")"

echo "=== Clippy: default ==="
cargo clippy --workspace -- -D warnings

echo "=== Clippy: component-model ==="
cargo clippy --workspace --features component-model -- -D warnings

echo "=== Clippy: all-features ==="
cargo clippy --workspace --all-features -- -D warnings

echo "=== Tests ==="
CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0 cargo test --workspace

echo "=== All gates passed ==="