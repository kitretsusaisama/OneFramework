# Kelson — run the live database lanes from a gitignored `.env`.
#
# `just test-live [lane]` calls this. The `justfile` already loads `.env` into the
# recipe environment (set dotenv-load), so this script mostly reports which
# variables are present (never their values) and runs the matching cargo test
# filters with the test target dir.
#
# A variable that is absent means its lane SKIPS — reported plainly, never
# counted as a pass. docs/engineering/KF04_CONT03_DURABLE_ADAPTERS.md: "a skipped
# environment-gated test is not evidence of database acceptance."

param(
    [ValidateSet("all", "kf04", "kf05", "kf08")]
    [string]$Lane = "all",
    [string]$TestTarget = "$HOME/.cache/kelson/test"
)

$ErrorActionPreference = "Stop"

$vars = @(
    "KEEL_TEST_MYSQL_PLATFORM_URL",
    "KEEL_TEST_POSTGRES_PLATFORM_URL",
    "KELSON_TEST_POSTGRES_PLATFORM_URL",
    "KELSON_TEST_POSTGRES_TENANT_URL",
    "KELSON_TEST_MYSQL_URL",
    "DATABASE_URL",
    "MYSQL_URL"
)

Write-Host "test-live: lane '$Lane'"
$present = 0
foreach ($v in $vars) {
    $value = [Environment]::GetEnvironmentVariable($v)
    if ([string]::IsNullOrWhiteSpace($value)) {
        Write-Host ("  {0,-40} (unset -> its lane skips)" -f $v)
    } else {
        # Show only the scheme and host, never the credentials.
        $shape = $value -replace '(://)[^@/]*@', '$1***@'
        Write-Host ("  {0,-40} {1}" -f $v, $shape)
        $present++
    }
}
Write-Host "test-live: $present of $($vars.Count) variable(s) set."
if ($present -eq 0) {
    Write-Host "test-live: no database variables set; every live lane will skip. Copy .env.example to .env and fill it in."
}

$common = @("--target-dir", $TestTarget)

function Run-Cargo([string[]]$CargoArgs) {
    Write-Host ("> cargo " + ($CargoArgs -join " "))
    & cargo @CargoArgs
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

if ($Lane -in @("all", "kf04")) {
    Run-Cargo (@("test", "-p", "adapters", "--features", "postgres,mysql",
                 "--test", "kf04_durable_outbox_tests", "--test", "kf04_durable_inbox_tests") + $common)
}
if ($Lane -in @("all", "kf08")) {
    Run-Cargo (@("test", "-p", "adapters", "--test", "kf08_sql_adapter_conformance") + $common)
}
if ($Lane -in @("all", "kf05")) {
    # These two lanes are #[ignore]d; run them explicitly.
    Run-Cargo (@("test", "-p", "adapters", "--features", "postgres", "--test",
                 "kf05_fencing_authority_tests", "--", "--ignored") + $common)
    Run-Cargo (@("test", "-p", "adapters", "--features", "mysql", "--test",
                 "kf05_fencing_authority_tests", "--", "--ignored") + $common)
}
