# Kelson — load a gitignored `.env` into the current process environment.
#
# Laravel-style: `cp .env.example .env`, fill in real secrets, then this loader
# sets them for the commands that follow in the same shell. No `dotenvy` crate
# (not in the offline cargo cache), no secrets in source control.
#
# Rules honoured:
#   - never prints key VALUES, only a count (so a `.env` with a password does not
#     leak into terminal logs / transcripts);
#   - `KEY=value`, optional surrounding quotes, `#` starts a comment on its own
#     line; inline `#` after an unquoted value is kept (SQL snippets can contain
#     `#`), so quote values that legitimately end with something that looks like
#     a comment;
#   - an existing environment variable wins (a real CI secret is not overwritten
#     by a stale local `.env`).

param(
    [string]$Path = (Join-Path $PSScriptRoot ".." "\.env")
)

$ResolvedPath = (Resolve-Path -LiteralPath $Path -ErrorAction SilentlyContinue)
if (-not $ResolvedPath) {
    Write-Error "No .env found at '$Path'. Copy .env.example to .env and fill it in."
    exit 1
}

$set = 0
$skipped = 0
foreach ($raw in Get-Content -LiteralPath $ResolvedPath -Encoding utf8) {
    $line = $raw.Trim()
    if ($line -eq "" -or $line.StartsWith("#")) { continue }

    $eq = $line.IndexOf("=")
    if ($eq -lt 1) { continue }

    $key = $line.Substring(0, $eq).Trim()
    $value = $line.Substring($eq + 1).Trim()

    if ($key -notmatch '^[A-Za-z_][A-Za-z0-9_]*$') { continue }

    if ($value.Length -ge 2) {
        $first = $value[0]
        $last = $value[$value.Length - 1]
        if (($first -eq '"' -and $last -eq '"') -or ($first -eq "'" -and $last -eq "'")) {
            $value = $value.Substring(1, $value.Length - 2)
        }
    }

    # A real environment variable (e.g. a CI secret) is never overwritten.
    if (Test-Path "Env:$key") {
        $skipped++
        continue
    }

    Set-Item -Path "Env:$key" -Value $value
    $set++
}

Write-Host "env-file: set $set key(s) from .env; $skipped already present (not overwritten)."
