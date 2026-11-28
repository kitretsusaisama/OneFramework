#!/usr/bin/env python3
"""Calculate the KF20 host identity digest for an exact canonical TPM AK PEM."""
from __future__ import annotations
import argparse
import base64
import hashlib
from pathlib import Path
import sys

ISSUER = "urn:kelson:attestation:tpm2-ak-sha256:v1"
DOMAIN = b"kelson-kf20-host-identity/v1\0"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ak_public_pem", type=Path)
    args = parser.parse_args()
    try:
        pem = args.ak_public_pem.read_bytes()
        if not pem or len(pem) > 8192 or b"\r" in pem or not pem.startswith(b"-----BEGIN PUBLIC KEY-----\n") or not pem.endswith(b"-----END PUBLIC KEY-----\n"):
            raise ValueError("AK PEM must be canonical LF-terminated PUBLIC KEY PEM under 8 KiB")
        lines = pem.decode("ascii").splitlines()
        if len(lines) < 3 or lines[0] != "-----BEGIN PUBLIC KEY-----" or lines[-1] != "-----END PUBLIC KEY-----":
            raise ValueError("AK PEM must contain exactly one PUBLIC KEY block")
        body = "".join(lines[1:-1]).encode("ascii")
        decoded = base64.b64decode(body, validate=True)
        if not decoded or base64.b64encode(decoded) != body:
            raise ValueError("AK PEM body is not canonical base64")
        ak_digest = hashlib.sha256(pem).hexdigest().encode("ascii")
        issuer = ISSUER.encode("ascii")
        digest = hashlib.sha256(DOMAIN + len(issuer).to_bytes(8, "big") + issuer + len(ak_digest).to_bytes(8, "big") + ak_digest).hexdigest()
        print(digest)
        return 0
    except (OSError, ValueError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
