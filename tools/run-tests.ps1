# run-tests.ps1 — Run the full test suite in all 3 clippy states
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

Write-Host "=== Clippy: default ===" -ForegroundColor Cyan
cargo clippy --workspace -- -D warnings

Write-Host "=== Clippy: component-model ===" -ForegroundColor Cyan
cargo clippy --workspace --features component-model -- -D warnings

Write-Host "=== Clippy: all-features ===" -ForegroundColor Cyan
cargo clippy --workspace --all-features -- -D warnings

Write-Host "=== Tests ===" -ForegroundColor Cyan
$env:CARGO_BUILD_JOBS = "1"
$env:CARGO_INCREMENTAL = "0"
cargo test --workspace

Write-Host "=== All gates passed ===" -ForegroundColor Green