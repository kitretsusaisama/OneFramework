$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$Kf00Status = 0
python scripts/kf00_repo_audit.py --report target/kf00/repository-audit.json
$Kf00Status = $LASTEXITCODE

$Kf01Status = 0
python scripts/kf01_architecture_guard.py --report target/kf01/architecture-report.json --dot target/kf01/dependency-graph.dot
$Kf01Status = $LASTEXITCODE

python -m unittest discover -s scripts/tests -v
$UnitStatus = $LASTEXITCODE

if ($Kf00Status -ne 0) {
    Write-Error "KF-01 blocked by KF-00 repository integrity (exit $Kf00Status)."
    exit $Kf00Status
}
if ($Kf01Status -ne 0) {
    Write-Error "KF-01 architecture governance has unresolved blockers (exit $Kf01Status)."
    exit $Kf01Status
}
if ($UnitStatus -ne 0) { exit $UnitStatus }

New-Item -ItemType Directory -Force target/kf01 | Out-Null
cargo metadata --locked --format-version 1 | Out-File -Encoding utf8 target/kf01/cargo-metadata.json
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$Commands = @(
    @('test', '-p', 'eghil-analyzer', '-p', 'eghil-arch-validation', '--locked'),
    @('fmt', '--all', '--', '--check'),
    @('check', '--workspace', '--all-targets', '--locked'),
    @('test', '--workspace', '--all-features', '--locked'),
    @('clippy', '--workspace', '--all-targets', '--all-features', '--locked', '--', '-D', 'warnings')
)
foreach ($Command in $Commands) {
    & cargo @Command
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
