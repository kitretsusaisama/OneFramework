# Generate canonical CycloneDX from the repository's locked dependency graph.
# xtask is the sole authoritative generator; no reduced fallback is permitted.
param([string]$Output = "sbom.cdx.json")
$ErrorActionPreference = "Stop"
$WorkspaceRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$Cargo = Get-Command cargo -ErrorAction SilentlyContinue
if (-not $Cargo) { throw "cargo is required; refusing to emit an incomplete SBOM" }
$CargoToml = Get-Content (Join-Path $WorkspaceRoot "Cargo.toml") -Raw
$VersionMatch = [regex]::Match($CargoToml, '(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"')
if (-not $VersionMatch.Success) { throw "workspace.package.version is not declared" }
$Version = $VersionMatch.Groups[1].Value
Push-Location $WorkspaceRoot
try {
    & cargo xtask sbom --lock (Join-Path $WorkspaceRoot "Cargo.lock") --version $Version --out $Output
    if ($LASTEXITCODE -ne 0) { throw "cargo xtask sbom failed with exit code $LASTEXITCODE" }
    & cargo xtask sbom --lock (Join-Path $WorkspaceRoot "Cargo.lock") --version $Version --out $Output --verify
    if ($LASTEXITCODE -ne 0) { throw "cargo xtask sbom verification failed with exit code $LASTEXITCODE" }
} finally { Pop-Location }
