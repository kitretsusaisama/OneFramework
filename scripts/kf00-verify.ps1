$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

python scripts/kf00_repo_audit.py --report target/kf00/repository-audit.json
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$Commands = @(
    @('metadata', '--locked', '--format-version', '1'),
    @('fmt', '--all', '--', '--check'),
    @('check', '--workspace', '--all-targets', '--locked'),
    @('test', '--workspace', '--all-features', '--locked'),
    @('clippy', '--workspace', '--all-targets', '--all-features', '--locked', '--', '-D', 'warnings')
)

foreach ($Command in $Commands) {
    & cargo @Command
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
