#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
for binary in cargo python3 swtpm tpm2_startup tpm2_createek tpm2_createak tpm2_quote tpm2_checkquote; do
  command -v "$binary" >/dev/null 2>&1 || { echo "missing required binary: $binary" >&2; exit 2; }
done

WORK="$(mktemp -d)"
SWTPM_PID=""
cleanup() {
  if [[ -n "$SWTPM_PID" ]]; then kill "$SWTPM_PID" >/dev/null 2>&1 || true; wait "$SWTPM_PID" 2>/dev/null || true; fi
  rm -rf "$WORK"
}
trap cleanup EXIT
mkdir -p "$WORK/state"
swtpm socket --tpmstate "dir=$WORK/state" --ctrl type=tcp,port=2322 --server type=tcp,port=2321 --flags not-need-init,startup-clear >"$WORK/swtpm.log" 2>&1 &
SWTPM_PID="$!"
export TPM2TOOLS_TCTI="swtpm:host=127.0.0.1,port=2321"
for _ in $(seq 1 50); do
  if tpm2_getcap properties-fixed >/dev/null 2>&1; then break; fi
  sleep 0.1
done
tpm2_startup -c

tpm2_createek -c 0x81010001 -G rsa -u "$WORK/ek-public.pem" -f pem
tpm2_createak -C 0x81010001 -c "$WORK/ak.ctx" -G rsa -s rsassa -g sha256 -u "$WORK/ak-public.pem" -f pem -n "$WORK/ak.name"

BOOT_SESSION_ID="$(python3 -c 'import uuid; print(uuid.uuid4().hex)')"
ISSUED_AT="$(python3 -c 'import time; print(int(time.time() * 1000))')"
AUTHORITY="kf22-swtpm-authority"
NODE="kf22-swtpm-node"
EPOCH="1"
NONCE="77777777777777777777777777777777"
SERVING_KEY_ID="kf22-swtpm-serving-key"
SERVING_PUBLIC_SHA="8888888888888888888888888888888888888888888888888888888888888888"
QUALIFIER="$(python3 "$ROOT/scripts/kf22_tpm2_qualifying_data.py" \
  --authority-key "$AUTHORITY" --node-id "$NODE" --identity-epoch "$EPOCH" \
  --challenge-nonce "$NONCE" --serving-key-id "$SERVING_KEY_ID" \
  --serving-public-key-sha256 "$SERVING_PUBLIC_SHA" --boot-session-id "$BOOT_SESSION_ID" \
  --issued-at-unix-ms "$ISSUED_AT")"

tpm2_quote -c "$WORK/ak.ctx" -l sha256:0,2,4,7,11 -q "$QUALIFIER" \
  -m "$WORK/quote.msg" -s "$WORK/quote.sig" -o "$WORK/quote.pcrs" -g sha256
# Minimal, valid crypto-agile TCG PC Client event log. The software TPM starts
# selected PCRs at zero and this fixture records no extending events, so replay
# must reproduce the all-zero quoted PCR values. It proves eventlog plumbing,
# not a representative production boot chain.
python3 - "$WORK/eventlog.bin" <<'PYLOG'
import struct
import sys

spec = (
    b"Spec ID Event03\0"
    + struct.pack("<I", 0)       # platformClass
    + bytes((0, 2, 2, 2))         # minor, major, errata, UINTN size
    + struct.pack("<I", 1)       # numberOfAlgorithms
    + struct.pack("<HH", 0x000B, 32)  # TPM_ALG_SHA256, digest size
    + bytes((0,))                 # vendorInfoSize
)
header = struct.pack("<II", 0, 3) + bytes(20) + struct.pack("<I", len(spec))
with open(sys.argv[1], "xb") as output:
    output.write(header)
    output.write(spec)
PYLOG
# Independent CLI check, including native TCG event-log replay, before the Rust adapter.
tpm2_checkquote -u "$WORK/ak-public.pem" -m "$WORK/quote.msg" -s "$WORK/quote.sig" \
  -f "$WORK/quote.pcrs" -e "$WORK/eventlog.bin" -g sha256 -q "$QUALIFIER"

# A structurally valid but altered event stream must not replay to the quoted
# PCRs. Add a PCR0 EV_ACTION record with a deliberately wrong SHA-256 digest;
# the quote remains unchanged, so native replay must reject it.
python3 - "$WORK/eventlog.bin" "$WORK/eventlog-tampered.bin" <<'PYTAMPER'
import struct
import sys

source, destination = sys.argv[1:]
log = open(source, "rb").read()
event = b"KF22 tampered event-log replay fixture"
record = (
    struct.pack("<II", 0, 5)       # PCRIndex 0, EV_ACTION
    + struct.pack("<I", 1)         # one digest
    + struct.pack("<H", 0x000B)    # TPM_ALG_SHA256
    + bytes(32)                     # intentionally incorrect replay digest
    + struct.pack("<I", len(event))
    + event
)
with open(destination, "xb") as output:
    output.write(log)
    output.write(record)
PYTAMPER
if tpm2_checkquote -u "$WORK/ak-public.pem" -m "$WORK/quote.msg" -s "$WORK/quote.sig" \
  -f "$WORK/quote.pcrs" -e "$WORK/eventlog-tampered.bin" -g sha256 -q "$QUALIFIER"; then
  echo "tampered TCG event log unexpectedly matched the signed PCRs" >&2
  exit 1
fi

echo "KF22 event-log replay tamper test: expected rejection observed"

export KF22_TPM2_CHECKQUOTE_PATH="$(command -v tpm2_checkquote)"
export KF22_TPM2_AK_PUBLIC_PEM_PATH="$WORK/ak-public.pem"
export KF22_TPM2_QUOTE_MESSAGE_PATH="$WORK/quote.msg"
export KF22_TPM2_QUOTE_SIGNATURE_PATH="$WORK/quote.sig"
export KF22_TPM2_PCR_SNAPSHOT_PATH="$WORK/quote.pcrs"
export KF22_TPM2_EVENT_LOG_PATH="$WORK/eventlog.bin"
export KF22_TPM2_BOOT_SESSION_ID="$BOOT_SESSION_ID"
export KF22_TPM2_ISSUED_AT_UNIX_MS="$ISSUED_AT"

cd "$ROOT"
cargo test --locked -p eghil-runtime-control --features fleet-attestation-tpm2 --test kf22_tpm2_live_tests -- --ignored --nocapture
