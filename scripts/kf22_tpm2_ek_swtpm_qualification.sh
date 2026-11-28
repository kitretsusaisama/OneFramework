#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
for binary in cargo python3 openssl swtpm tpm2_getcap tpm2_startup tpm2_createek tpm2_createak tpm2_readpublic tpm2_makecredential tpm2_activatecredential; do
  command -v "$binary" >/dev/null 2>&1 || { echo "missing required binary: $binary" >&2; exit 2; }
done

WORK="$(mktemp -d)"
SWTPM_PID=""
cleanup() {
  if [[ -n "$SWTPM_PID" ]]; then kill "$SWTPM_PID" >/dev/null 2>&1 || true; wait "$SWTPM_PID" 2>/dev/null || true; fi
  rm -rf "$WORK"
}
trap cleanup EXIT
chmod 700 "$WORK"
mkdir -m 700 "$WORK/state"
swtpm socket --tpmstate "dir=$WORK/state" --ctrl type=tcp,port=2324 --server type=tcp,port=2323 --flags not-need-init,startup-clear >"$WORK/swtpm.log" 2>&1 &
SWTPM_PID="$!"
export TPM2TOOLS_TCTI="swtpm:host=127.0.0.1,port=2323"
for _ in $(seq 1 50); do
  if tpm2_getcap properties-fixed >/dev/null 2>&1; then break; fi
  sleep 0.1
done
tpm2_startup -c

# Create a software TPM EK and an AK under its endorsement hierarchy.
tpm2_createek -c 0x81010001 -G rsa -u "$WORK/ek-public.pem" -f pem
tpm2_createak -C 0x81010001 -c "$WORK/ak.ctx" -G rsa -s rsassa -g sha256 -u "$WORK/ak-public.pem" -f pem -n "$WORK/ak.name"

# The local test root is explicitly software-test only. It exercises certificate
# profile validation and MakeCredential/ActivateCredential plumbing, never
# physical hardware identity or production manufacturer trust.
python3 - "$WORK" <<'PYFIXTURE'
from datetime import datetime, timedelta, timezone
from pathlib import Path
import sys
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import NameOID, ObjectIdentifier

work = Path(sys.argv[1])
now = datetime.now(timezone.utc).replace(tzinfo=None)
ek_public = serialization.load_pem_public_key((work / "ek-public.pem").read_bytes())
ca_key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
ca_name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "KF22 SWTPM TEST ONLY Root")])
ca = (
    x509.CertificateBuilder().subject_name(ca_name).issuer_name(ca_name)
    .public_key(ca_key.public_key()).serial_number(x509.random_serial_number())
    .not_valid_before(now - timedelta(days=1)).not_valid_after(now + timedelta(days=7))
    .add_extension(x509.BasicConstraints(ca=True, path_length=1), critical=True)
    .add_extension(x509.KeyUsage(
        digital_signature=True, content_commitment=False, key_encipherment=False,
        data_encipherment=False, key_agreement=False, key_cert_sign=True,
        crl_sign=True, encipher_only=None, decipher_only=None,
    ), critical=True)
    .add_extension(x509.SubjectKeyIdentifier.from_public_key(ca_key.public_key()), critical=False)
    .sign(ca_key, hashes.SHA256())
)
attributes = [
    x509.NameAttribute(ObjectIdentifier("2.23.133.2.1"), "id:4B454C53"),
    x509.NameAttribute(ObjectIdentifier("2.23.133.2.2"), "KF22 SWTPM Test TPM"),
    x509.NameAttribute(ObjectIdentifier("2.23.133.2.3"), "test-only"),
]
ek_cert = (
    x509.CertificateBuilder()
    .subject_name(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "KF22 SWTPM Test EK")]))
    .issuer_name(ca_name).public_key(ek_public).serial_number(x509.random_serial_number())
    .not_valid_before(now - timedelta(days=1)).not_valid_after(now + timedelta(days=3))
    .add_extension(x509.BasicConstraints(ca=False, path_length=None), critical=True)
    .add_extension(x509.KeyUsage(
        digital_signature=False, content_commitment=False, key_encipherment=True,
        data_encipherment=False, key_agreement=False, key_cert_sign=False,
        crl_sign=False, encipher_only=None, decipher_only=None,
    ), critical=True)
    .add_extension(x509.SubjectAlternativeName([x509.DirectoryName(x509.Name(attributes))]), critical=False)
    .add_extension(x509.ExtendedKeyUsage([ObjectIdentifier("2.23.133.8.1")]), critical=False)
    .add_extension(x509.AuthorityKeyIdentifier.from_issuer_public_key(ca_key.public_key()), critical=False)
    .add_extension(x509.SubjectKeyIdentifier.from_public_key(ek_public), critical=False)
    .sign(ca_key, hashes.SHA256())
)
(work / "test-ek-chain.pem").write_bytes(ek_cert.public_bytes(serialization.Encoding.PEM))
(work / "test-manufacturer-root.pem").write_bytes(ca.public_bytes(serialization.Encoding.PEM))
PYFIXTURE

resolved() { readlink -f "$(command -v "$1")"; }
digest() { python3 - "$1" <<'PYHASH'
import hashlib, pathlib, sys
print(hashlib.sha256(pathlib.Path(sys.argv[1]).read_bytes()).hexdigest())
PYHASH
}
OPENSSL="$(resolved openssl)"
READPUBLIC="$(resolved tpm2_readpublic)"
MAKECREDENTIAL="$(resolved tpm2_makecredential)"
ACTIVATECREDENTIAL="$(resolved tpm2_activatecredential)"

python3 "$ROOT/scripts/kf22_tpm2_ek_enroll.py" \
  --ek-certificate-chain "$WORK/test-ek-chain.pem" \
  --manufacturer-trust-anchors "$WORK/test-manufacturer-root.pem" \
  --manufacturer-roots-review-ref "KF22-SWTPM-TEST-ONLY-NOT-PRODUCTION" \
  --qualification-class software-test \
  --ek-context 0x81010001 --ak-context "$WORK/ak.ctx" \
  --openssl "$OPENSSL" --openssl-sha256 "$(digest "$OPENSSL")" \
  --tpm2-readpublic "$READPUBLIC" --tpm2-readpublic-sha256 "$(digest "$READPUBLIC")" \
  --tpm2-makecredential "$MAKECREDENTIAL" --tpm2-makecredential-sha256 "$(digest "$MAKECREDENTIAL")" \
  --tpm2-activatecredential "$ACTIVATECREDENTIAL" --tpm2-activatecredential-sha256 "$(digest "$ACTIVATECREDENTIAL")" \
  --challenge-nonce "$(python3 -c 'import secrets; print(secrets.token_hex(32))')" \
  --tcti "$TPM2TOOLS_TCTI" --output "$WORK/enrollment-report.json"

python3 - "$WORK/enrollment-report.json" <<'PYASSERT'
import json, pathlib, sys
report = json.loads(pathlib.Path(sys.argv[1]).read_text())
assert report["qualification_class"] == "software-test"
assert report["hardware_backed_candidate"] is False
assert report["enrollment_entry"]["hardware_backed"] is False
assert report["enrollment_entry"]["enrollment_method"] == "operator-pinned-software-or-unverified"
assert report["provenance"]["activatecredential_secret_match"] is True
print("KF22 EK certificate + MakeCredential/ActivateCredential swtpm test: PASS (software-only; not hardware trust)")
PYASSERT
