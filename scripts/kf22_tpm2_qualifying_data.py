#!/usr/bin/env python3
"""Produce the exact 32-byte TPM quote qualifyingData for KF22 v1."""
from __future__ import annotations

import argparse
import hashlib
import re
import struct
import sys

HEX = re.compile(r"^[0-9a-f]+$")
DOMAIN = b"kelson-kf22-tpm2-quote-qualification/v1\0"


def decode_hex(value: str, expected_bytes: int, field: str) -> bytes:
    if len(value) != expected_bytes * 2 or not HEX.fullmatch(value):
        raise ValueError(f"{field} must be exactly {expected_bytes} bytes of lowercase hex")
    return bytes.fromhex(value)


def lp(value: bytes) -> bytes:
    if len(value) > 0xFFFFFFFF:
        raise ValueError("length-prefixed value is too large")
    return struct.pack(">I", len(value)) + value


def build(args: argparse.Namespace) -> str:
    if not args.authority_key or len(args.authority_key.encode("utf-8")) > 160:
        raise ValueError("authority key is empty or too long")
    if not args.node_id or len(args.node_id.encode("utf-8")) > 128:
        raise ValueError("node ID is empty or too long")
    if not 0 < args.identity_epoch <= 0xFFFFFFFFFFFFFFFF:
        raise ValueError("identity epoch must fit a positive u64")
    if not 0 < args.issued_at_unix_ms <= 0x7FFFFFFFFFFFFFFF:
        raise ValueError("issue time must fit a positive i64")
    if not args.serving_key_id or len(args.serving_key_id.encode("utf-8")) > 128:
        raise ValueError("serving key ID is empty or too long")

    payload = b"".join((
        DOMAIN,
        lp(args.authority_key.encode("utf-8")),
        lp(args.node_id.encode("utf-8")),
        struct.pack(">Q", args.identity_epoch),
        decode_hex(args.challenge_nonce, 16, "challenge nonce"),
        lp(args.serving_key_id.encode("utf-8")),
        decode_hex(args.serving_public_key_sha256, 32, "serving public key digest"),
        decode_hex(args.boot_session_id, 16, "boot session ID"),
        struct.pack(">q", args.issued_at_unix_ms),
    ))
    return hashlib.sha256(payload).hexdigest()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--authority-key", required=True)
    parser.add_argument("--node-id", required=True)
    parser.add_argument("--identity-epoch", type=int, required=True)
    parser.add_argument("--challenge-nonce", required=True)
    parser.add_argument("--serving-key-id", required=True)
    parser.add_argument("--serving-public-key-sha256", required=True)
    parser.add_argument("--boot-session-id", required=True)
    parser.add_argument("--issued-at-unix-ms", type=int, required=True)
    args = parser.parse_args()
    try:
        print(build(args))
        return 0
    except (ValueError, OverflowError, struct.error) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
