# Generate SLSA v1 / in-toto build provenance using the canonical xtask.
# Signing keys are supplied only on a protected signing worker, never on the
# build worker. This script makes no reproducibility claim by itself.
param(
    [string]$Manifest = "dist/install-manifest.json",
    [string]$Output = "dist/provenance.intoto.json",
    [string]$Dist = "dist",
    [string]$Sbom = "",
    [string]$SigningKey = "",
    [string]$KeyId = "release-provenance"
)
$ErrorActionPreference = "Stop"
$WorkspaceRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$Cargo = Get-Command cargo -ErrorAction SilentlyContinue
if (-not $Cargo) { throw "cargo is required; refusing to emit placeholder provenance" }
$ManifestPath = if ([System.IO.Path]::IsPathRooted($Manifest)) { $Manifest } else { Join-Path $WorkspaceRoot $Manifest }
$OutputPath = if ([System.IO.Path]::IsPathRooted($Output)) { $Output } else { Join-Path $WorkspaceRoot $Output }
$DistPath = if ([System.IO.Path]::IsPathRooted($Dist)) { $Dist } else { Join-Path $WorkspaceRoot $Dist }
if (-not (Test-Path -LiteralPath $ManifestPath -PathType Leaf)) { throw "install manifest not found: $ManifestPath" }
$Args = @("xtask", "provenance", "--manifest", $ManifestPath, "--out", $OutputPath, "--dist", $DistPath)
if ($Sbom) { $SbomPath = if ([System.IO.Path]::IsPathRooted($Sbom)) { $Sbom } else { Join-Path $WorkspaceRoot $Sbom }; $Args += @("--sbom", $SbomPath) }
if ($SigningKey) {
    if (-not (Test-Path -LiteralPath $SigningKey -PathType Leaf)) { throw "signing key file not found" }
    $Args += @("--sign-key", $SigningKey, "--key-id", $KeyId)
}
Push-Location $WorkspaceRoot
try {
    & cargo @Args
    if ($LASTEXITCODE -ne 0) { throw "cargo xtask provenance failed with exit code $LASTEXITCODE" }
} finally { Pop-Location }
