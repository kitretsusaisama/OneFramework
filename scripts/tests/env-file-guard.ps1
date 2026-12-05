# Guard the .env loader: it must parse Laravel-style files, quote correctly,
# and NEVER overwrite a real environment variable (a CI secret) with a local
# .env value. Prints no secret values.
$ErrorActionPreference = "Stop"

$loader = Join-Path $PSScriptRoot "..\env-file.ps1"
$failures = 0

function Check($name, $condition) {
    if ($condition) {
        Write-Host "ok   - $name"
    } else {
        Write-Host "FAIL - $name"
        $script:failures++
    }
}

$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("kel-env-" + [guid]::NewGuid().ToString("N") + ".env")
try {
    @"
# a comment line
KEEL_TEST_MYSQL_PLATFORM_URL=mysql://u:p@127.0.0.1:3306/db
QUOTED_DOUBLE="value with spaces"
QUOTED_SINGLE='single quoted'
INLINE_HASH=abc#def
PADDED =   spaced
PRESET_GUARD=from-dotenv
"@ | Set-Content -LiteralPath $tmp -Encoding utf8

    # A pre-existing env var must survive (simulates a real CI secret).
    $env:PRESET_GUARD = "from-ci"

    & $loader -Path $tmp | Out-Null

    Check "plain value parsed"        ($env:KEEL_TEST_MYSQL_PLATFORM_URL -eq "mysql://u:p@127.0.0.1:3306/db")
    Check "double quotes stripped"    ($env:QUOTED_DOUBLE -eq "value with spaces")
    Check "single quotes stripped"    ($env:QUOTED_SINGLE -eq "single quoted")
    Check "inline hash kept"          ($env:INLINE_HASH -eq "abc#def")
    Check "padded key/value trimmed"  ($env:PADDED -eq "spaced")
    Check "existing env NOT overwritten" ($env:PRESET_GUARD -eq "from-ci")
}
finally {
    Remove-Item -LiteralPath $tmp -ErrorAction SilentlyContinue
    "KEEL_TEST_MYSQL_PLATFORM_URL","QUOTED_DOUBLE","QUOTED_SINGLE","INLINE_HASH","PADDED","PRESET_GUARD" |
        ForEach-Object { Remove-Item -Path "Env:$_" -ErrorAction SilentlyContinue }
}

if ($failures -gt 0) {
    Write-Host "env-file guard: FAIL ($failures)"
    exit 1
}
Write-Host "env-file guard: PASS"
