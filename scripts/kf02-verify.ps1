$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root
New-Item -ItemType Directory -Force -Path 'target/kf02' | Out-Null

$Kf00 = 0; $Kf01 = 0; $Kf02 = 0
python scripts/kf00_repo_audit.py --report target/kf02/kf00-repository-audit.json
$Kf00 = $LASTEXITCODE
python scripts/kf01_architecture_guard.py --report target/kf02/kf01-architecture-report.json --dot target/kf02/kf01-dependency-graph.dot
$Kf01 = $LASTEXITCODE
python scripts/kf02_contract_guard.py --report target/kf02/contract-report.json
$Kf02 = $LASTEXITCODE
python -m py_compile scripts/kf02_contract_guard.py scripts/tests/test_kf02_contract_guard.py
if ($LASTEXITCODE -ne 0) { throw 'KF-02 Python compile check failed.' }
python -m unittest discover -s scripts/tests -v
if ($LASTEXITCODE -ne 0) { throw 'KF-02 regression suite failed.' }
if ($Kf00 -ne 0 -or $Kf01 -ne 0 -or $Kf02 -ne 0) {
    Write-Error 'KF-02 remains blocked. Inspect target/kf02 reports; no Cargo success is claimed.'
    exit 1
}
if (-not (Get-Command cargo -ErrorAction SilentlyContinue) -or -not (Get-Command rustc -ErrorAction SilentlyContinue)) {
    Write-Error 'Rust toolchain unavailable; Cargo validation was not run.'
    exit 2
}
cargo fmt --all -- --check
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo test -p kernel -p eghil-core -p runtime -p testkit --all-targets --locked
exit $LASTEXITCODE
