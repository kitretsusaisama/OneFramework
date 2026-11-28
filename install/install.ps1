# Kelson installer for Windows (W8/D18).
#
# Resolves a release's install-manifest.json, verifies the ZIP's SHA-256, and
# installs kelson.exe into %USERPROFILE%\.kelson\bin. No admin required and
# no silent fallback when a checksum disagrees.
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File install.ps1 [-Version X.Y.Z]
#       [-DryRun] [-BaseUrl URL] [-InstallDir DIR] [-NoPathUpdate]
#
# Environment:
#   KELSON_RELEASE_BASE  release download root (default: newest GitHub Release)
#   KELSON_INSTALL_DIR   install directory (default: %USERPROFILE%\.kelson\bin)
#   KELSON_REPOSITORY    owner/repo override (default: kitretsusaisama/kelson)
#   KELSON_RELEASE_TRUST_DIR  out-of-band directory of <key-id>.pem release-role keys
#   KELSON_REQUIRE_PROVENANCE  defaults to required; explicitly set 0/false/no
#                        only for non-HTTPS staging (refused for HTTPS origins)
#
# Evidence: the manifest signature is always verified before parsing. When
# present, the SBOM digest is checked; signed in-toto/SLSA provenance is
# mandatory by default and binds the manifest, SBOM and archive digests.

[CmdletBinding()]
param(
    [string]$Version = "",
    [string]$BaseUrl = "",
    [string]$InstallDir = "",
    [switch]$DryRun,
    [switch]$NoPathUpdate
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$Repo = if ($env:KELSON_REPOSITORY) { $env:KELSON_REPOSITORY } else { 'kitretsusaisama/kelson' }
$DefaultBase = "https://github.com/$Repo/releases/latest/download"
$RequireProvenance = $true
if ($env:KELSON_REQUIRE_PROVENANCE) {
    switch ($env:KELSON_REQUIRE_PROVENANCE.ToLowerInvariant()) {
        '1' { $RequireProvenance = $true }
        'true' { $RequireProvenance = $true }
        'yes' { $RequireProvenance = $true }
        '0' { $RequireProvenance = $false }
        'false' { $RequireProvenance = $false }
        'no' { $RequireProvenance = $false }
        default {
            Write-Error "install [!!]: KELSON_REQUIRE_PROVENANCE must be 1/true/yes or 0/false/no (got '$($env:KELSON_REQUIRE_PROVENANCE)')"
            exit 1
        }
    }
}
$BaseUrlExplicit = $PSBoundParameters.ContainsKey('BaseUrl')
if (-not $BaseUrl -and $env:KELSON_RELEASE_BASE) { $BaseUrl = $env:KELSON_RELEASE_BASE }
if (-not $InstallDir) {
    if ($env:KELSON_INSTALL_DIR) { $InstallDir = $env:KELSON_INSTALL_DIR }
    else { $InstallDir = Join-Path $env:USERPROFILE '.kelson\bin' }
}

function Say([string]$Message) { Write-Host "install: $Message" }

if ($Version -and $Version -notmatch '^[0-9A-Za-z.+-]+$') {
    Write-Error "install [!!]: -Version must be a release identifier (got '$Version')"
    exit 1
}

if ($env:KELSON_TARGET) {
    if ($env:KELSON_TARGET -ne 'x86_64-pc-windows-msvc') {
        Write-Error "install [!!]: KELSON_TARGET '$($env:KELSON_TARGET)' is not a Windows release target"
        exit 1
    }
    $Target = 'x86_64-pc-windows-msvc'
} else {
    $Arch = $env:PROCESSOR_ARCHITECTURE
    if ($env:PROCESSOR_ARCHITEW6432) { $Arch = $env:PROCESSOR_ARCHITEW6432 }
    if ($Arch -eq 'AMD64') { $Target = 'x86_64-pc-windows-msvc' }
    elseif ($Arch -eq 'ARM64') {
        Write-Error "install [!!]: no ARM64 Windows build is published yet; use an x64 shell or build from source"
        exit 1
    } else {
        Write-Error "install [!!]: unsupported architecture '$Arch'"
        exit 1
    }
}
$Kind = 'zip'
$Binary = 'kelson.exe'

if (-not $BaseUrl) {
    if ($Version) {
        $BaseUrl = "https://github.com/$Repo/releases/download/kelson%2Fplatform-v$Version"
    } else {
        $BaseUrl = $DefaultBase
    }
}
$BaseUrl = $BaseUrl.TrimEnd('/')
if ($BaseUrl -match '^https://' -and -not $RequireProvenance) {
    throw 'refusing to disable required provenance for an HTTPS release origin'
}
if ($BaseUrl -notmatch '^https://') {
    if ($BaseUrl -match '^(http|file)://' -and ($BaseUrlExplicit -or $env:KELSON_RELEASE_BASE)) {
        Say "warning: non-HTTPS release base (staging only): $BaseUrl"
    } else {
        Write-Error "install [!!]: base URL must be https:// (got '$BaseUrl')"
        exit 1
    }
}
if ($BaseUrl -like '*/install-manifest.json') { $ManifestUrl = $BaseUrl }
else { $ManifestUrl = "$BaseUrl/install-manifest.json" }
$Suffix = '/install-manifest.json'
if (-not $ManifestUrl.EndsWith($Suffix)) {
    Write-Error "install [!!]: internal: manifest URL does not end in install-manifest.json: $ManifestUrl"
    exit 1
}
$ReleaseRoot = $ManifestUrl.Substring(0, $ManifestUrl.Length - $Suffix.Length)

function Fetch-File([string]$Url, [string]$OutFile) {
    try {
        Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile $OutFile
    } catch {
        throw "download failed: $Url ($($_.Exception.Message))"
    }
}

function Verify-ReleaseSignature([string]$SignaturePath, [string]$PayloadPath, [string]$Label, [string]$SlsaManifestPath = '', [switch]$ValidateInstallManifest) {
    if (-not $env:KELSON_RELEASE_TRUST_DIR) {
        throw 'KELSON_RELEASE_TRUST_DIR must point to out-of-band pinned release-role PEM keys'
    }
    $Verifier = Join-Path $PSScriptRoot 'verify-release-signature.py'
    $Python = Get-Command 'python3' -ErrorAction SilentlyContinue
    $PythonPrefix = @()
    if (-not $Python) { $Python = Get-Command 'python' -ErrorAction SilentlyContinue }
    if (-not $Python) {
        $Python = Get-Command 'py' -ErrorAction SilentlyContinue
        if ($Python) { $PythonPrefix = @('-3') }
    }
    if (-not $Python) { throw 'Python 3 is required for strict Ed25519 release-signature verification' }
    $PythonArgs = @($PythonPrefix) + @(
        $Verifier, '--signature', $SignaturePath, '--payload', $PayloadPath,
        '--trust-dir', $env:KELSON_RELEASE_TRUST_DIR
    )
    if ($SlsaManifestPath) { $PythonArgs += @('--slsa-manifest', $SlsaManifestPath) }
    if ($ValidateInstallManifest) { $PythonArgs += @('--validate-install-manifest') }
    & $Python.Source @PythonArgs
    if ($LASTEXITCODE -ne 0) { throw "$Label signature or signed-manifest subject validation failed against the pinned release trust directory" }
}

$Tmp = Join-Path ([IO.Path]::GetTempPath()) ("kelson-install-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $Tmp | Out-Null

try {
    $ManifestPath = Join-Path $Tmp 'install-manifest.json'
    Say "fetching $ManifestUrl"
    Fetch-File $ManifestUrl $ManifestPath
    $ManifestSignaturePath = Join-Path $Tmp 'install-manifest.json.sig'
    Fetch-File "$ReleaseRoot/install-manifest.json.sig" $ManifestSignaturePath
    Verify-ReleaseSignature $ManifestSignaturePath $ManifestPath 'install manifest' '' -ValidateInstallManifest
    Say 'install manifest signature verified'
    $Manifest = Get-Content -Raw -Path $ManifestPath | ConvertFrom-Json
    if ($Manifest.schema -ne 1) {
        throw "unsupported install-manifest schema '$($Manifest.schema)' (this installer reads schema 1)"
    }
    if (-not $Manifest.version) { throw 'the manifest names no version' }
    if ($Version -and $Version -ne $Manifest.version) {
        throw "asked for $Version but the manifest describes $($Manifest.version)"
    }
    $Asset = @($Manifest.assets | Where-Object { $_.target -eq $Target }) | Select-Object -First 1
    if (-not $Asset) { throw "release $($Manifest.version) has no build for $Target" }
    if ($Asset.kind -ne $Kind) { throw "the $Target asset is '$($Asset.kind)', this installer unpacks '$Kind'" }
    if ($Asset.binary -ne $Binary) { throw "the $Target asset names binary '$($Asset.binary)', expected '$Binary'" }
    if ($Asset.sha256 -notmatch '^[0-9a-f]{64}$') { throw "the $Target asset sha256 is not 64 lowercase hex characters" }
    $ArchiveName = "kelson-$($Manifest.version)-$Target.$Kind"
    if (-not $Asset.url.EndsWith("/$ArchiveName")) {
        throw "asset URL does not end in $ArchiveName`: $($Asset.url)"
    }

    $SbomFile = $null
    $SbomSha = $null
    if ($null -ne $Manifest.sbom) {
        $SbomFile = [string]$Manifest.sbom.file
        $SbomSha = [string]$Manifest.sbom.sha256
        if (-not $SbomFile) { throw "the manifest's sbom field names no file" }
        if ($SbomFile.StartsWith('.') -or $SbomFile -notmatch '^[0-9A-Za-z._+-]+$') {
            throw "the manifest's SBOM file is not a plain release file name: '$SbomFile'"
        }
        if ($SbomSha -notmatch '^[0-9a-f]{64}$') {
            throw "the manifest's SBOM sha256 is not 64 lowercase hex characters"
        }
    }
    $ProvenanceFile = "kelson-$($Manifest.version).intoto.json"
    if ($RequireProvenance -and -not $SbomFile) {
        throw "KELSON_REQUIRE_PROVENANCE=1 but the manifest declares no SBOM evidence to chain"
    }

    Say "release $($Manifest.version) for $Target (min $($Asset.min_os))"
    Say "sha256  $($Asset.sha256)"
    if ($SbomFile) { Say "sbom    $SbomFile (sha256 $SbomSha)" }
    if ($RequireProvenance) { Say "provenance required: $ProvenanceFile" }

    if ($DryRun) {
        Say 'dry run - no archive/evidence payloads were downloaded and no files were written'
        Say "  archive $($Asset.url)"
        Say "  install $(Join-Path $InstallDir $Binary)"
        Say 'dry run complete; rerun without -DryRun to install'
        return
    }

    if ($SbomFile) {
        $SbomPath = Join-Path $Tmp $SbomFile
        Say "fetching SBOM $SbomFile"
        Fetch-File "$ReleaseRoot/$SbomFile" $SbomPath
        $SbomActual = (Get-FileHash -Algorithm SHA256 -Path $SbomPath).Hash.ToLowerInvariant()
        if ($SbomActual -ne $SbomSha) {
            throw "SBOM checksum mismatch for $SbomFile (manifest $SbomSha, download $SbomActual) - refusing to install"
        }
        Say 'SBOM verified'
    }

    if ($RequireProvenance) {
        $ProvenancePath = Join-Path $Tmp $ProvenanceFile
        Say "fetching provenance $ProvenanceFile"
        Fetch-File "$ReleaseRoot/$ProvenanceFile" $ProvenancePath
        $ProvenanceSignaturePath = "$ProvenancePath.sig"
        Fetch-File "$ReleaseRoot/$ProvenanceFile.sig" $ProvenanceSignaturePath
        Verify-ReleaseSignature $ProvenanceSignaturePath $ProvenancePath 'provenance' $ManifestPath
        Say 'provenance signature and complete manifest subject set verified (in-toto v1 / SLSA v1)'
    }

    $Archive = Join-Path $Tmp $ArchiveName
    Say "downloading $($Asset.url)"
    Fetch-File $Asset.url $Archive
    $Actual = (Get-FileHash -Algorithm SHA256 -Path $Archive).Hash.ToLowerInvariant()
    if ($Actual -ne $Asset.sha256) {
        throw "checksum mismatch for $ArchiveName (manifest $($Asset.sha256), download $Actual) - refusing to install"
    }
    Say 'checksum verified'

    $Unpack = Join-Path $Tmp 'unpack'
    Expand-Archive -Path $Archive -DestinationPath $Unpack -Force
    $Unpacked = Join-Path $Unpack $Binary
    if (-not (Test-Path -LiteralPath $Unpacked)) { throw "the archive does not contain $Binary" }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $Dest = Join-Path $InstallDir $Binary
    $Staged = Join-Path $InstallDir ('.kelson.new.' + [guid]::NewGuid().ToString('N'))
    Copy-Item -LiteralPath $Unpacked -Destination $Staged -Force
    Move-Item -LiteralPath $Staged -Destination $Dest -Force
    Say "installed $Dest"

    if (-not $NoPathUpdate) {
        $UserPath = [Environment]::GetEnvironmentVariable('Path', 'User')
        $Present = $false
        if ($UserPath) {
            foreach ($Entry in ($UserPath -split ';')) {
                if ($Entry.TrimEnd('\') -ieq $InstallDir.TrimEnd('\')) { $Present = $true; break }
            }
        }
        if (-not $Present) {
            $NewPath = if ($UserPath) { $UserPath.TrimEnd(';') + ';' + $InstallDir } else { $InstallDir }
            [Environment]::SetEnvironmentVariable('Path', $NewPath, 'User')
            $env:Path = $env:Path + ';' + $InstallDir
            Say "added $InstallDir to the user PATH (no admin needed)"
        }
    }

    Say "verify with:  & '$Dest' --version"
} catch {
    Write-Error "install [!!]: $($_.Exception.Message)"
    exit 1
} finally {
    Remove-Item -Recurse -Force $Tmp -ErrorAction SilentlyContinue
}
