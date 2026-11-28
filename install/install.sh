#!/usr/bin/env bash
# Kelson installer (W8/D18).
#
# Resolves a release's install-manifest.json, verifies the archive's SHA-256,
# and installs `kelson` into ~/.kelson/bin. No admin, no piping a download
# into a shell, no silent fallback when a checksum disagrees.
#
# Usage: install.sh [--version X.Y.Z] [--dry-run] [--base-url URL]
#                   [--install-dir DIR]
#
# Environment:
#   KELSON_RELEASE_BASE  release download root (default: newest GitHub Release)
#   KELSON_INSTALL_DIR   install directory (default: ~/.kelson/bin)
#   KELSON_TARGET        override the detected Rust target (see below)
#   KELSON_REPOSITORY    owner/repo override (default: kitretsusaisama/kelson)
#   KELSON_RELEASE_TRUST_DIR  out-of-band directory of <key-id>.pem release-role keys
#   KELSON_REQUIRE_PROVENANCE  defaults to required; 0/false/no is staging-only
#                        and is refused for HTTPS release origins
#
# Evidence: the manifest is always signature-verified before parsing. When
# present, the SBOM digest is checked; signed in-toto/SLSA provenance is
# mandatory by default and binds the manifest, SBOM and archive digests.

set -euo pipefail

INSTALLER_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
REPO="${KELSON_REPOSITORY:-kitretsusaisama/kelson}"
DEFAULT_BASE="https://github.com/${REPO}/releases/latest/download"
INSTALL_DIR="${KELSON_INSTALL_DIR:-${HOME}/.kelson/bin}"
VERSION=""
BASE_URL="${KELSON_RELEASE_BASE:-}"
BASE_URL_EXPLICIT=0
DRY_RUN=0
TARGET_OVERRIDE="${KELSON_TARGET:-}"
TMP=""

say() { printf 'install: %s\n' "$*"; }
die() { printf 'install [!!]: %s\n' "$*" >&2; exit 1; }
cleanup() { if [ -n "${TMP:-}" ]; then rm -rf "$TMP"; fi; }
trap cleanup EXIT

usage() {
    cat <<'EOF'
Kelson installer

  --version X.Y.Z     install that exact release (default: newest)
  --base-url URL      release download root, or a full install-manifest.json
  --install-dir DIR   where the kelson binary lands (default ~/.kelson/bin)
  --dry-run           resolve + print the plan; download and write nothing
  -h, --help          this text

The archive is verified against the SHA-256 in the manifest before anything
is installed. A mismatch aborts with a non-zero exit and changes nothing.
When the manifest carries an SBOM, its digest is verified too. A signed
in-toto/SLSA statement is required by default and must name the manifest, SBOM
and archive digests. Provenance may be disabled only for non-HTTPS staging.
EOF
}

# Production installs require both the signed manifest and signed provenance.
# Disabling provenance is permitted only for an explicitly selected non-HTTPS
# staging origin; it never disables the mandatory manifest signature.
REQUIRE_PROVENANCE=1
case "${KELSON_REQUIRE_PROVENANCE:-}" in
    ""|1|true|yes) REQUIRE_PROVENANCE=1 ;;
    0|false|no) REQUIRE_PROVENANCE=0 ;;
    *) die "KELSON_REQUIRE_PROVENANCE must be 1/true/yes or 0/false/no (got '${KELSON_REQUIRE_PROVENANCE:-}')" ;;
esac

while [ $# -gt 0 ]; do
    case "$1" in
        --version)
            [ $# -ge 2 ] || die "--version needs a value"
            VERSION="$2"; shift 2 ;;
        --version=*)
            VERSION="${1#*=}"; shift ;;
        --base-url)
            [ $# -ge 2 ] || die "--base-url needs a value"
            BASE_URL="$2"; BASE_URL_EXPLICIT=1; shift 2 ;;
        --base-url=*)
            BASE_URL="${1#*=}"; BASE_URL_EXPLICIT=1; shift ;;
        --install-dir)
            [ $# -ge 2 ] || die "--install-dir needs a value"
            INSTALL_DIR="$2"; shift 2 ;;
        --install-dir=*)
            INSTALL_DIR="${1#*=}"; shift ;;
        --dry-run)
            DRY_RUN=1; shift ;;
        -h|--help)
            usage; exit 0 ;;
        *)
            die "unknown argument: $1 (use --help)" ;;
    esac
done

case "$VERSION" in
    "") ;;
    *[!0-9A-Za-z.+-]*) die "--version must be a release identifier (got '$VERSION')" ;;
esac

detect_target() {
    if [ -n "$TARGET_OVERRIDE" ]; then
        case "$TARGET_OVERRIDE" in
            x86_64-unknown-linux-gnu|aarch64-unknown-linux-gnu|\
            x86_64-unknown-linux-musl|aarch64-unknown-linux-musl|\
            x86_64-apple-darwin|aarch64-apple-darwin)
                printf '%s' "$TARGET_OVERRIDE"; return ;;
            *)
                die "KELSON_TARGET '$TARGET_OVERRIDE' is not a Unix release target (Windows uses install.ps1)" ;;
        esac
    fi
    os=$(uname -s 2>/dev/null) || die "uname is required to detect the platform"
    arch=$(uname -m 2>/dev/null) || die "uname is required to detect the platform"
    case "$arch" in
        x86_64|amd64) arch=x86_64 ;;
        aarch64|arm64) arch=aarch64 ;;
        *) die "unsupported architecture: $arch" ;;
    esac
    case "$os" in
        Linux)
            libc=gnu
            if [ -f /etc/alpine-release ] || ls /lib/ld-musl-* >/dev/null 2>&1; then
                libc=musl
            fi
            printf '%s-unknown-linux-%s' "$arch" "$libc" ;;
        Darwin)
            printf '%s-apple-darwin' "$arch" ;;
        MINGW*|MSYS*|CYGWIN*)
            die "this is install.sh; on Windows run install.ps1" ;;
        *)
            die "unsupported OS: $os" ;;
    esac
}

TARGET=$(detect_target)
KIND=tar.gz
BIN=kelson

if [ -z "$BASE_URL" ]; then
    if [ -n "$VERSION" ]; then
        BASE_URL="https://github.com/${REPO}/releases/download/kelson%2Fplatform-v${VERSION}"
    else
        BASE_URL="$DEFAULT_BASE"
    fi
fi
BASE_URL="${BASE_URL%/}"
case "$BASE_URL" in
    https://*)
        [ "$REQUIRE_PROVENANCE" -eq 1 ] || die "refusing to disable required provenance for an HTTPS release origin" ;;
    http://*|file://*)
        if [ "$BASE_URL_EXPLICIT" -ne 1 ] && [ -z "${KELSON_RELEASE_BASE:-}" ]; then
            die "refusing a non-HTTPS release base: $BASE_URL"
        fi
        say "warning: non-HTTPS release base (staging only): $BASE_URL" ;;
    *)
        die "base URL must be https:// (got '$BASE_URL')" ;;
esac

case "$BASE_URL" in
    */install-manifest.json) MANIFEST_URL="$BASE_URL" ;;
    *) MANIFEST_URL="${BASE_URL}/install-manifest.json" ;;
esac
case "$MANIFEST_URL" in
    */install-manifest.json) RELEASE_ROOT="${MANIFEST_URL%/install-manifest.json}" ;;
    *) die "internal: manifest URL does not end in install-manifest.json: $MANIFEST_URL" ;;
esac

fetch() {
    local url=$1
    local out=$2
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --proto '=https,http,file' --tlsv1.2 "$url" -o "$out" \
            || die "download failed: $url"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$out" "$url" || die "download failed: $url"
    else
        die "curl or wget is required"
    fi
}

verify_release_signature() {
    local signature_file=$1
    local payload_file=$2
    local label=$3
    local slsa_manifest=${4:-}
    local validate_manifest=${5:-0}
    [ -n "${KELSON_RELEASE_TRUST_DIR:-}" ] \
        || die "KELSON_RELEASE_TRUST_DIR must point to out-of-band pinned release-role PEM keys"
    command -v python3 >/dev/null 2>&1 || die "python3 is required for strict Ed25519 release-signature verification"
    command -v openssl >/dev/null 2>&1 || die "OpenSSL is required for strict Ed25519 release-signature verification"
    if [ -n "$slsa_manifest" ]; then
        python3 "$INSTALLER_DIR/verify-release-signature.py" \
            --signature "$signature_file" --payload "$payload_file" \
            --trust-dir "$KELSON_RELEASE_TRUST_DIR" --slsa-manifest "$slsa_manifest" \
            || die "$label signature or signed-manifest subject validation failed"
    elif [ "$validate_manifest" -eq 1 ]; then
        python3 "$INSTALLER_DIR/verify-release-signature.py" \
            --signature "$signature_file" --payload "$payload_file" \
            --trust-dir "$KELSON_RELEASE_TRUST_DIR" --validate-install-manifest \
            || die "$label signature or strict manifest validation failed"
    else
        python3 "$INSTALLER_DIR/verify-release-signature.py" \
            --signature "$signature_file" --payload "$payload_file" \
            --trust-dir "$KELSON_RELEASE_TRUST_DIR" \
            || die "$label signature verification failed against the pinned release trust directory"
    fi
}

sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{print $1}'
    elif command -v openssl >/dev/null 2>&1; then
        openssl dgst -sha256 "$1" | awk '{print $NF}'
    else
        die "no SHA-256 tool found (sha256sum, shasum, or openssl)"
    fi
}

TMP=$(mktemp -d "${TMPDIR:-/tmp}/kelson-install.XXXXXX") \
    || die "cannot create a temporary directory"

MANIFEST="$TMP/install-manifest.json"
say "fetching ${MANIFEST_URL}"
fetch "$MANIFEST_URL" "$MANIFEST"
MANIFEST_SIGNATURE="$TMP/install-manifest.json.sig"
say "fetching signed manifest envelope"
fetch "${RELEASE_ROOT}/install-manifest.json.sig" "$MANIFEST_SIGNATURE"
verify_release_signature "$MANIFEST_SIGNATURE" "$MANIFEST" "install manifest" "" 1
say "install manifest signature verified"

schema=$(sed -n 's/^  "schema": \([0-9][0-9]*\).*$/\1/p' "$MANIFEST" | head -n 1)
[ "$schema" = "1" ] || die "unsupported install-manifest schema '${schema:-missing}' (this installer reads schema 1)"

top_field() {
    sed -n "s/^  \"$1\":[[:space:]]*\"\\([^\"]*\\)\".*$/\\1/p" "$MANIFEST" | head -n 1
}
line_field() {
    printf '%s\n' "$1" | sed -n "s/.*\"$2\":[[:space:]]*\"\\([^\"]*\\)\".*/\\1/p" | head -n 1
}
manifest_version=$(top_field version)
[ -n "$manifest_version" ] || die "the manifest names no version"
if [ -n "$VERSION" ] && [ "$VERSION" != "$manifest_version" ]; then
    die "asked for $VERSION but the manifest describes $manifest_version"
fi

ASSET_LINE=$(grep -E "\"target\":[[:space:]]*\"$TARGET\"" "$MANIFEST" | head -n 1 || true)
[ -n "$ASSET_LINE" ] || die "release $manifest_version has no build for $TARGET"
asset_field() {
    printf '%s\n' "$ASSET_LINE" | sed -n "s/.*\"$1\":[[:space:]]*\"\\([^\"]*\\)\".*/\\1/p" | head -n 1
}
url=$(asset_field url)
sha=$(asset_field sha256)
kind=$(asset_field kind)
min_os=$(asset_field min_os)
binary=$(asset_field binary)

[ -n "$url" ] || die "the $TARGET asset has no url"
[ -n "$kind" ] || die "the $TARGET asset has no archive kind"
[ "$kind" = "$KIND" ] || die "the $TARGET asset is '$kind', this installer unpacks '$KIND'"
[ "$binary" = "$BIN" ] || die "the $TARGET asset names binary '$binary', expected '$BIN'"
case "$sha" in
    ""|*[!0-9a-f]*) die "the $TARGET asset has no lowercase hex sha256" ;;
esac
[ "${#sha}" -eq 64 ] || die "the $TARGET asset sha256 is not 64 hex characters"

archive_name="kelson-${manifest_version}-${TARGET}.${kind}"
case "$url" in
    */"$archive_name") ;;
    *) die "asset URL does not end in $archive_name: $url" ;;
esac

# Schema 1 evidence: an SBOM line is either null (older release) or a
# one-line {file, sha256}. A non-null field we cannot parse is refused, never
# skipped: silently installing with unverifiable evidence is the failure this
# gate exists to prevent.
SBOM_FILE=""
SBOM_SHA=""
sbom_line=$(grep -m1 '^[[:space:]]*"sbom":' "$MANIFEST" || true)
case "$sbom_line" in
    "") ;;
    *'"sbom": null'*|*'"sbom":null'*) ;;
    *)
        SBOM_FILE=$(line_field "$sbom_line" file)
        SBOM_SHA=$(line_field "$sbom_line" sha256)
        [ -n "$SBOM_FILE" ] || die "the manifest's sbom field names no file"
        [ -n "$SBOM_SHA" ] || die "the manifest's sbom field names no sha256"
        case "$SBOM_FILE" in
            .*|*/*|*\\*|*[!0-9A-Za-z._+-]*) die "the manifest's SBOM file is not a plain release file name: '$SBOM_FILE'" ;;
        esac
        case "$SBOM_SHA" in
            ""|*[!0-9a-f]*) die "the manifest's SBOM sha256 is not lowercase hex" ;;
        esac
        [ "${#SBOM_SHA}" -eq 64 ] || die "the manifest's SBOM sha256 is not 64 hex characters"
        ;;
esac

provenance_file="kelson-${manifest_version}.intoto.json"
if [ "$REQUIRE_PROVENANCE" -eq 1 ] && [ -z "$SBOM_FILE" ]; then
    die "KELSON_REQUIRE_PROVENANCE=1 but the manifest declares no SBOM evidence to chain"
fi

say "release $manifest_version for $TARGET (min $min_os)"
say "sha256  $sha"
if [ -n "$SBOM_FILE" ]; then
    say "sbom    $SBOM_FILE (sha256 $SBOM_SHA)"
fi
if [ "$REQUIRE_PROVENANCE" -eq 1 ]; then
    say "provenance required: $provenance_file"
fi

if [ "$DRY_RUN" -eq 1 ]; then
    say "dry run - no archive/evidence payloads were downloaded and no files were written"
    say "  archive $url"
    say "  install $INSTALL_DIR/$BIN"
    say "dry run complete; rerun without --dry-run to install"
    exit 0
fi

if [ -n "$SBOM_FILE" ]; then
    sbom_path="$TMP/$SBOM_FILE"
    say "fetching SBOM $SBOM_FILE"
    fetch "${RELEASE_ROOT}/${SBOM_FILE}" "$sbom_path"
    sbom_actual=$(sha256_of "$sbom_path")
    if [ "$sbom_actual" != "$SBOM_SHA" ]; then
        die "SBOM checksum mismatch for $SBOM_FILE (manifest $SBOM_SHA, download $sbom_actual) - refusing to install"
    fi
    say "SBOM verified"
fi

if [ "$REQUIRE_PROVENANCE" -eq 1 ]; then
    provenance_path="$TMP/$provenance_file"
    say "fetching provenance $provenance_file"
    fetch "${RELEASE_ROOT}/${provenance_file}" "$provenance_path"
    provenance_signature="$TMP/${provenance_file}.sig"
    fetch "${RELEASE_ROOT}/${provenance_file}.sig" "$provenance_signature"
    verify_release_signature "$provenance_signature" "$provenance_path" "provenance" "$MANIFEST"
    say "provenance signature and complete manifest subject set verified (in-toto v1 / SLSA v1)"
fi

archive="$TMP/$archive_name"
say "downloading $url"
fetch "$url" "$archive"
actual=$(sha256_of "$archive")
if [ "$actual" != "$sha" ]; then
    die "checksum mismatch for $archive_name (manifest $sha, download $actual) - refusing to install"
fi
say "checksum verified"

unpack="$TMP/unpack"
mkdir -p "$unpack"
tar -xzf "$archive" -C "$unpack" || die "cannot unpack $archive_name"
[ -f "$unpack/$BIN" ] || die "the archive does not contain $BIN"

mkdir -p "$INSTALL_DIR" || die "cannot create $INSTALL_DIR"
dest="$INSTALL_DIR/$BIN"
staged="$INSTALL_DIR/.kelson.new.$$"
cp "$unpack/$BIN" "$staged" || die "cannot write $staged"
chmod 755 "$staged"
if ! mv -f "$staged" "$dest"; then
    rm -f "$staged"
    die "cannot replace $dest (check permissions; a running binary can lock it)"
fi
say "installed $dest"

case ":${PATH:-}:" in
    *":$INSTALL_DIR:"*) ;;
    *) say "add it to PATH:  export PATH=\"$INSTALL_DIR:\$PATH\"" ;;
esac
say "verify with:  $dest --version"
