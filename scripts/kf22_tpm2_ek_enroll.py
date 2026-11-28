#!/usr/bin/env python3
"""Operator-side TPM 2.0 EK certificate validation and ActivateCredential enrollment.

This tool produces an auditable enrollment report; it does not sign or install
KELSON trust manifests. A separately controlled `tpm-ak-enrollment` authority
must review and sign the returned enrollment_entry before the AK is trusted.
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import hmac
import json
import os
import re
import shlex
import signal
import stat
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Iterable

SCHEMA = "https://kelson.dev/attestation/tpm2-ek-activation-report/v1"
ENTRY_METHOD = "ek-certificate-and-activate-credential"
MAX_CHAIN_BYTES = 64 * 1024
MAX_CERTS = 8
MAX_TOOL_BYTES = 64 * 1024 * 1024
MAX_TOOL_OUTPUT = 1024 * 1024
MAX_TIMEOUT_SECONDS = 30
DOMAIN_ACTIVATION = b"kelson-kf22-ek-activatecredential-record/v1\0"
PEM_CERT_RE = re.compile(rb"-----BEGIN CERTIFICATE-----\s+[A-Za-z0-9+/=\r\n]+?-----END CERTIFICATE-----\s*")
HANDLE_RE = re.compile(r"0x[0-9a-fA-F]{8}\Z")
HEX_RE = re.compile(r"[0-9a-f]{64}\Z")


class EnrollmentError(Exception):
    pass


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def read_regular_file(path: Path, *, maximum: int, label: str) -> bytes:
    try:
        info = path.lstat()
    except OSError as exc:
        raise EnrollmentError(f"cannot stat {label}: {exc}") from exc
    if stat.S_ISLNK(info.st_mode) or not stat.S_ISREG(info.st_mode):
        raise EnrollmentError(f"{label} must be a regular non-symlink file")
    if info.st_size <= 0 or info.st_size > maximum:
        raise EnrollmentError(f"{label} is empty or exceeds {maximum} bytes")
    try:
        return path.read_bytes()
    except OSError as exc:
        raise EnrollmentError(f"cannot read {label}: {exc}") from exc


def pem_der(block: bytes) -> bytes:
    body = re.sub(rb"-----BEGIN CERTIFICATE-----|-----END CERTIFICATE-----|\s+", b"", block)
    try:
        return base64.b64decode(body, validate=True)
    except ValueError as exc:
        raise EnrollmentError("PEM certificate base64 is invalid") from exc


def split_pem_certificates(raw: bytes, label: str, *, minimum: int, maximum: int) -> list[bytes]:
    if len(raw) > MAX_CHAIN_BYTES:
        raise EnrollmentError(f"{label} exceeds the {MAX_CHAIN_BYTES}-byte bound")
    blocks = list(PEM_CERT_RE.finditer(raw))
    remainder = PEM_CERT_RE.sub(b"", raw)
    if remainder.strip():
        raise EnrollmentError(f"{label} contains data outside canonical PEM certificate blocks")
    if not minimum <= len(blocks) <= maximum:
        raise EnrollmentError(f"{label} must contain between {minimum} and {maximum} certificates")
    result: list[bytes] = []
    seen: set[str] = set()
    for match in blocks:
        block = match.group(0).strip() + b"\n"
        body = re.sub(rb"-----BEGIN CERTIFICATE-----|-----END CERTIFICATE-----|\s+", b"", block)
        try:
            der = base64.b64decode(body, validate=True)
        except ValueError as exc:
            raise EnrollmentError(f"{label} contains invalid PEM base64") from exc
        if not der or len(der) > 16 * 1024:
            raise EnrollmentError(f"{label} contains an empty or oversized certificate")
        digest = sha256(der)
        if digest in seen:
            raise EnrollmentError(f"{label} contains a duplicate certificate")
        seen.add(digest)
        result.append(block)
    return result


def pinned_tool(path_text: str, digest: str, label: str) -> Path:
    path = Path(path_text)
    if not path.is_absolute():
        raise EnrollmentError(f"{label} path must be absolute")
    if not HEX_RE.fullmatch(digest):
        raise EnrollmentError(f"{label} SHA-256 must be 64 lowercase hex characters")
    try:
        info = path.lstat()
    except OSError as exc:
        raise EnrollmentError(f"cannot stat {label}: {exc}") from exc
    if stat.S_ISLNK(info.st_mode) or not stat.S_ISREG(info.st_mode):
        raise EnrollmentError(f"{label} must be a regular non-symlink file")
    if not (info.st_mode & stat.S_IXUSR) or info.st_mode & 0o022:
        raise EnrollmentError(f"{label} must be executable and not group/world writable")
    if info.st_size <= 0 or info.st_size > MAX_TOOL_BYTES:
        raise EnrollmentError(f"{label} executable size is outside policy")
    verify_tool(path, digest, label)
    return path


def verify_tool(path: Path, digest: str, label: str) -> None:
    raw = read_regular_file(path, maximum=MAX_TOOL_BYTES, label=f"{label} executable")
    if not hmac.compare_digest(sha256(raw), digest):
        raise EnrollmentError(f"{label} executable digest changed or does not match its pin")


def run_tool(path: Path, digest: str, label: str, args: list[str], *, timeout: int, tcti: str | None = None) -> bytes:
    verify_tool(path, digest, label)
    env = {"LC_ALL": "C", "PATH": "/usr/bin:/bin"}
    if tcti:
        if len(tcti) > 512 or "\x00" in tcti or "\n" in tcti:
            raise EnrollmentError("TPM TCTI string is malformed or oversized")
        env["TPM2TOOLS_TCTI"] = tcti
    try:
        child = subprocess.Popen(
            [str(path), *args], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, env=env, close_fds=True, start_new_session=(os.name == "posix"),
        )
    except OSError as exc:
        raise EnrollmentError(f"cannot execute {label}: {exc}") from exc
    try:
        stdout, stderr = child.communicate(timeout=min(max(timeout, 1), MAX_TIMEOUT_SECONDS))
    except subprocess.TimeoutExpired:
        if os.name == "posix":
            try:
                os.killpg(child.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        else:
            child.kill()
        child.communicate()
        raise EnrollmentError(f"{label} exceeded its {timeout}-second deadline")
    verify_tool(path, digest, label)
    if len(stdout) > MAX_TOOL_OUTPUT or len(stderr) > MAX_TOOL_OUTPUT:
        raise EnrollmentError(f"{label} produced oversized output")
    if child.returncode != 0:
        detail = stderr.decode("utf-8", "replace")[:512].replace("\n", " ")
        raise EnrollmentError(f"{label} failed with exit status {child.returncode}: {detail}")
    return stdout


def atomic_write(path: Path, data: bytes, *, force: bool) -> None:
    path = path.absolute()
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.exists() and not force:
        raise EnrollmentError(f"output already exists (use --force to replace): {path}")
    fd, temporary = tempfile.mkstemp(prefix=f".{path.name}.", dir=str(path.parent))
    temp_path = Path(temporary)
    try:
        os.fchmod(fd, 0o600)
        with os.fdopen(fd, "wb") as output:
            output.write(data)
            output.flush()
            os.fsync(output.fileno())
        os.replace(temp_path, path)
        try:
            directory_fd = os.open(path.parent, os.O_DIRECTORY)
            try:
                os.fsync(directory_fd)
            finally:
                os.close(directory_fd)
        except (AttributeError, OSError):
            pass
    finally:
        try:
            temp_path.unlink()
        except FileNotFoundError:
            pass


def context_argument(value: str, label: str) -> str:
    if HANDLE_RE.fullmatch(value):
        return value
    path = Path(value)
    if not path.is_absolute():
        raise EnrollmentError(f"{label} must be an absolute context path or TPM handle 0xXXXXXXXX")
    info = path.lstat()
    if stat.S_ISLNK(info.st_mode) or not stat.S_ISREG(info.st_mode) or info.st_size <= 0 or info.st_size > 1024 * 1024:
        raise EnrollmentError(f"{label} context must be a bounded regular non-symlink file")
    return str(path)


def copy_auth_file(value: str | None, workspace: Path, label: str) -> str | None:
    if value is None:
        return None
    source = Path(value)
    raw = read_regular_file(source, maximum=4096, label=label)
    if os.name == "posix" and (source.stat().st_mode & 0o077):
        raise EnrollmentError(f"{label} must have owner-only permissions (0600 or stricter)")
    target = workspace / (label.lower().replace(" ", "-") + ".auth")
    target.write_bytes(raw)
    os.chmod(target, 0o600)
    return f"file:{target}"


def openssl_text(openssl: Path, digest: str, cert_path: Path) -> str:
    output = run_tool(openssl, digest, "OpenSSL", ["x509", "-in", str(cert_path), "-noout", "-text"], timeout=10)
    try:
        return output.decode("utf-8", "strict")
    except UnicodeDecodeError as exc:
        raise EnrollmentError("OpenSSL returned non-UTF-8 certificate text") from exc


def extension_block(text: str, title: str) -> tuple[str, str] | None:
    lines = text.splitlines()
    for index, line in enumerate(lines):
        if title in line:
            header = line.strip()
            body = lines[index + 1].strip() if index + 1 < len(lines) else ""
            return header, body
    return None


def validate_ek_profile(text: str) -> tuple[str, str]:
    basic = extension_block(text, "X509v3 Basic Constraints")
    if not basic or "critical" not in basic[0].lower() or "CA:FALSE" not in basic[1]:
        raise EnrollmentError("EK certificate must contain critical BasicConstraints CA:FALSE")
    usage = extension_block(text, "X509v3 Key Usage")
    if not usage or "critical" not in usage[0].lower():
        raise EnrollmentError("EK certificate must contain critical Key Usage")
    aki = extension_block(text, "X509v3 Authority Key Identifier")
    if not aki or not aki[1]:
        raise EnrollmentError("EK certificate must contain Authority Key Identifier")
    san = extension_block(text, "X509v3 Subject Alternative Name")
    if not san:
        raise EnrollmentError("EK certificate must contain Subject Alternative Name")
    lines = text.splitlines()
    san_index = next(index for index, line in enumerate(lines) if "X509v3 Subject Alternative Name" in line)
    san_lines: list[str] = []
    for line in lines[san_index + 1:]:
        if line.strip().startswith("X509v3 ") or line.strip().startswith("Signature Algorithm:"):
            break
        san_lines.append(line.strip())
    san_text = " ".join(san_lines)
    if "DirName:" not in san_text:
        raise EnrollmentError("EK certificate SAN must include TPM attributes in a directoryName")
    required_san = (
        ("tcg-at-tpmManufacturer", "2.23.133.2.1"),
        ("tcg-at-tpmModel", "2.23.133.2.2"),
        ("tcg-at-tpmVersion", "2.23.133.2.3"),
    )
    for friendly, oid in required_san:
        if friendly not in san_text and oid not in san_text:
            raise EnrollmentError(f"EK certificate SAN lacks required {friendly} attribute")
    eku = extension_block(text, "X509v3 Extended Key Usage")
    if eku and "Endorsement Key Certificate" not in eku[1] and "2.23.133.8.1" not in eku[1]:
        raise EnrollmentError("EK certificate ExtendedKeyUsage, when present, must contain tcg-kp-EKCertificate")

    algorithm_line = next((line.strip() for line in text.splitlines() if "Public Key Algorithm:" in line), "")
    key_usage = usage[1]
    if "rsa" in algorithm_line.lower():
        if "Key Encipherment" not in key_usage:
            raise EnrollmentError("RSA EK certificate must authorize Key Encipherment")
        kind = "rsa"
    elif "id-ecPublicKey" in algorithm_line or "ecPublicKey" in algorithm_line:
        if "Key Agreement" not in key_usage:
            raise EnrollmentError("ECC EK certificate must authorize Key Agreement")
        kind = "ecc"
    else:
        raise EnrollmentError("EK certificate public-key algorithm is not an approved RSA/ECC profile")
    # This deployment profile deliberately accepts only commonly supported EK sizes/curves.
    if kind == "rsa":
        match = re.search(r"Public-Key:\s*\((\d+) bit\)", text)
        if not match or not 2048 <= int(match.group(1)) <= 4096:
            raise EnrollmentError("RSA EK key size must be between 2048 and 4096 bits")
        group = f"rsa-{match.group(1)}"
    else:
        match = re.search(r"ASN1 OID:\s*([A-Za-z0-9-]+)", text)
        if not match or match.group(1) not in {"prime256v1", "secp384r1"}:
            raise EnrollmentError("ECC EK must use prime256v1 or secp384r1")
        group = match.group(1)
    return kind, group


def pubkey_der(openssl: Path, digest: str, public_pem: Path) -> bytes:
    return run_tool(openssl, digest, "OpenSSL", ["pkey", "-pubin", "-in", str(public_pem), "-outform", "DER"], timeout=10)


def public_key_description(openssl: Path, digest: str, public_pem: Path) -> tuple[str, str]:
    output = run_tool(openssl, digest, "OpenSSL", ["pkey", "-pubin", "-in", str(public_pem), "-text", "-noout"], timeout=10).decode("utf-8", "strict")
    if "Public-Key:" in output and "Modulus:" in output:
        match = re.search(r"Public-Key:\s*\((\d+) bit\)", output)
        if not match or not 2048 <= int(match.group(1)) <= 4096:
            raise EnrollmentError("TPM public key RSA size is outside 2048..4096 bits")
        return "rsa", f"rsa-{match.group(1)}"
    if "ASN1 OID:" in output:
        match = re.search(r"ASN1 OID:\s*([A-Za-z0-9-]+)", output)
        if match and match.group(1) in {"prime256v1", "secp384r1"}:
            return "ecc", match.group(1)
    raise EnrollmentError("TPM public key is not an approved RSA/ECC public key")


def verify_chain(openssl: Path, digest: str, leaf: Path, intermediates: Path | None, anchors: Path, now_unix: int) -> None:
    anchor_bundle = read_regular_file(anchors, maximum=MAX_CHAIN_BYTES, label="manufacturer trust anchors")
    for index, block in enumerate(split_pem_certificates(anchor_bundle, "manufacturer trust anchors", minimum=1, maximum=MAX_CERTS)):
        anchor_path = anchors.parent / f"manufacturer-root-{index}.pem"
        anchor_path.write_bytes(block)
        os.chmod(anchor_path, 0o600)
        anchor_text = openssl_text(openssl, digest, anchor_path)
        basic = extension_block(anchor_text, "X509v3 Basic Constraints")
        usage = extension_block(anchor_text, "X509v3 Key Usage")
        if not basic or "CA:TRUE" not in basic[1] or not usage or "Certificate Sign" not in usage[1]:
            raise EnrollmentError("manufacturer trust anchor must be a CA with KeyCertSign usage")
    args = ["verify", "-x509_strict", "-attime", str(now_unix), "-CAfile", str(anchors)]
    if intermediates is not None:
        args.extend(["-untrusted", str(intermediates)])
    args.append(str(leaf))
    run_tool(openssl, digest, "OpenSSL", args, timeout=15)


def parse_args(argv: Iterable[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ek-certificate-chain", required=True, help="PEM bundle: EK leaf first, then intermediates; no root")
    parser.add_argument("--manufacturer-trust-anchors", required=True, help="Offline PEM bundle of approved TPM manufacturer CA roots")
    parser.add_argument("--manufacturer-roots-review-ref", required=True, help="Change/approval reference for the manufacturer-root trust review")
    parser.add_argument("--qualification-class", required=True, choices=("hardware", "software-test"), help="Explicitly select production hardware enrollment or software-TPM test mode")
    parser.add_argument("--ek-context", required=True, help="TPM EK context file or persistent handle 0xXXXXXXXX")
    parser.add_argument("--ak-context", required=True, help="TPM AK context file or persistent handle 0xXXXXXXXX")
    parser.add_argument("--ak-auth-file", help="Optional owner-only (0600) AK authorization file")
    parser.add_argument("--ek-auth-file", help="Optional owner-only (0600) EK authorization file")
    parser.add_argument("--openssl", required=True)
    parser.add_argument("--openssl-sha256", required=True)
    parser.add_argument("--tpm2-readpublic", required=True)
    parser.add_argument("--tpm2-readpublic-sha256", required=True)
    parser.add_argument("--tpm2-makecredential", required=True)
    parser.add_argument("--tpm2-makecredential-sha256", required=True)
    parser.add_argument("--tpm2-activatecredential", required=True)
    parser.add_argument("--tpm2-activatecredential-sha256", required=True)
    parser.add_argument("--challenge-nonce", required=True, help="Fresh 32-byte control-plane challenge, lowercase hex")
    parser.add_argument("--tcti", help="Optional TPM2TOOLS_TCTI value")
    parser.add_argument("--now-unix-ms", type=int, default=int(time.time() * 1000))
    parser.add_argument("--output", required=True, help="New JSON report path (mode 0600)")
    parser.add_argument("--force", action="store_true", help="Atomically replace an existing report")
    return parser.parse_args(argv)


def execute(args: argparse.Namespace) -> dict:
    if not re.fullmatch(r"[0-9a-f]{64}", args.challenge_nonce):
        raise EnrollmentError("challenge nonce must be 32 bytes of lowercase hex")
    review_ref = args.manufacturer_roots_review_ref.strip()
    if args.now_unix_ms <= 0 or not review_ref or len(review_ref) > 256:
        raise EnrollmentError("time or manufacturer-root approval reference is invalid")
    if args.qualification_class == "hardware":
        if not re.fullmatch(r"[A-Z0-9][A-Z0-9._/-]{2,127}", review_ref) or any(token in review_ref.upper() for token in ("TEST", "SIM", "SWTPM")):
            raise EnrollmentError("hardware enrollment requires a reviewed production manufacturer-root approval reference")
    elif "TEST" not in review_ref.upper() and "SWTPM" not in review_ref.upper():
        raise EnrollmentError("software-test mode requires an explicitly test-only approval reference")
    openssl = pinned_tool(args.openssl, args.openssl_sha256, "OpenSSL")
    readpublic = pinned_tool(args.tpm2_readpublic, args.tpm2_readpublic_sha256, "tpm2_readpublic")
    makecredential = pinned_tool(args.tpm2_makecredential, args.tpm2_makecredential_sha256, "tpm2_makecredential")
    activatecredential = pinned_tool(args.tpm2_activatecredential, args.tpm2_activatecredential_sha256, "tpm2_activatecredential")
    ek_context = context_argument(args.ek_context, "EK context")
    ak_context = context_argument(args.ak_context, "AK context")

    chain_raw = read_regular_file(Path(args.ek_certificate_chain), maximum=MAX_CHAIN_BYTES, label="EK certificate chain")
    anchor_raw = read_regular_file(Path(args.manufacturer_trust_anchors), maximum=MAX_CHAIN_BYTES, label="manufacturer trust anchors")
    chain = split_pem_certificates(chain_raw, "EK certificate chain", minimum=1, maximum=MAX_CERTS)
    anchors = split_pem_certificates(anchor_raw, "manufacturer trust anchors", minimum=1, maximum=MAX_CERTS)
    anchor_der_hashes = {sha256(pem_der(anchor)) for anchor in anchors}
    if any(sha256(pem_der(item)) in anchor_der_hashes for item in chain):
        raise EnrollmentError("EK chain must not embed a trust-anchor certificate")

    with tempfile.TemporaryDirectory(prefix="kelson-kf22-ek-") as temporary:
        workspace = Path(temporary)
        os.chmod(workspace, 0o700)
        leaf_path = workspace / "ek-leaf.pem"
        intermediate_path = workspace / "ek-intermediates.pem"
        anchors_path = workspace / "manufacturer-roots.pem"
        ek_public_path = workspace / "ek-public.pem"
        ak_public_path = workspace / "ak-public.pem"
        ak_name_path = workspace / "ak-name.bin"
        secret_path = workspace / "credential-secret.bin"
        credential_path = workspace / "credential.blob"
        activated_path = workspace / "activated-secret.bin"
        leaf_path.write_bytes(chain[0]); os.chmod(leaf_path, 0o600)
        if len(chain) > 1:
            intermediate_path.write_bytes(b"".join(chain[1:])); os.chmod(intermediate_path, 0o600)
        anchors_path.write_bytes(b"".join(anchors)); os.chmod(anchors_path, 0o600)
        ak_auth = copy_auth_file(args.ak_auth_file, workspace, "AK authorization")
        ek_auth = copy_auth_file(args.ek_auth_file, workspace, "EK authorization")

        verify_chain(openssl, args.openssl_sha256, leaf_path, intermediate_path if len(chain) > 1 else None, anchors_path, args.now_unix_ms // 1000)
        cert_text = openssl_text(openssl, args.openssl_sha256, leaf_path)
        ek_kind, ek_group = validate_ek_profile(cert_text)

        run_tool(readpublic, args.tpm2_readpublic_sha256, "tpm2_readpublic", ["-c", ek_context, "-o", str(ek_public_path), "-f", "pem"], timeout=10, tcti=args.tcti)
        run_tool(readpublic, args.tpm2_readpublic_sha256, "tpm2_readpublic", ["-c", ak_context, "-o", str(ak_public_path), "-f", "pem", "-n", str(ak_name_path)], timeout=10, tcti=args.tcti)
        ek_pem = read_regular_file(ek_public_path, maximum=16 * 1024, label="TPM EK public key")
        ak_pem = read_regular_file(ak_public_path, maximum=16 * 1024, label="TPM AK public key")
        ak_name = read_regular_file(ak_name_path, maximum=128, label="TPM AK Name")
        if len(ak_name) != 34 or ak_name[:2] != b"\x00\x0b":
            raise EnrollmentError("TPM AK Name must be a SHA-256 TPM Name (algorithm 0x000b + 32 bytes)")
        cert_public_path = workspace / "ek-certificate-public.pem"
        cert_public = run_tool(openssl, args.openssl_sha256, "OpenSSL", ["x509", "-in", str(leaf_path), "-pubkey", "-noout"], timeout=10)
        cert_public_path.write_bytes(cert_public); os.chmod(cert_public_path, 0o600)
        cert_der = pubkey_der(openssl, args.openssl_sha256, cert_public_path)
        ek_der = pubkey_der(openssl, args.openssl_sha256, ek_public_path)
        if not hmac.compare_digest(cert_der, ek_der):
            raise EnrollmentError("manufacturer EK certificate public key does not match the TPM EK object")
        ak_kind, ak_group = public_key_description(openssl, args.openssl_sha256, ak_public_path)
        if ak_kind not in {"rsa", "ecc"}:
            raise EnrollmentError("TPM AK public key algorithm is unsupported")
        # Use the control-plane challenge itself as the MakeCredential secret.
        # Its 32-byte width matches the enforced SHA-256 AK Name algorithm, so
        # ActivateCredential proves possession against this exact enrollment nonce.
        secret = bytes.fromhex(args.challenge_nonce)
        secret_path.write_bytes(secret); os.chmod(secret_path, 0o600)
        run_tool(makecredential, args.tpm2_makecredential_sha256, "tpm2_makecredential", [
            "-u", str(ek_public_path), "-s", str(secret_path), "-n", str(ak_name_path),
            "-o", str(credential_path), "-G", ek_kind,
        ], timeout=15)
        credential = read_regular_file(credential_path, maximum=16 * 1024, label="TPM MakeCredential blob")
        activate_args = ["-c", ak_context, "-C", ek_context, "-i", str(credential_path), "-o", str(activated_path)]
        if ak_auth is not None:
            activate_args.extend(["-p", ak_auth])
        if ek_auth is not None:
            activate_args.extend(["-P", ek_auth])
        run_tool(activatecredential, args.tpm2_activatecredential_sha256, "tpm2_activatecredential", activate_args, timeout=15, tcti=args.tcti)
        activated = read_regular_file(activated_path, maximum=4096, label="TPM ActivateCredential response")
        if not hmac.compare_digest(secret, activated):
            raise EnrollmentError("TPM ActivateCredential did not recover the credential secret on this EK/AK pair")

        provenance = {
            "schema": SCHEMA,
            "enrolled_at_unix_ms": args.now_unix_ms,
            "manufacturer_roots_review_ref": args.manufacturer_roots_review_ref,
            "manufacturer_trust_anchors_sha256": sha256(anchor_raw),
            "ek_certificate_chain_sha256": sha256(chain_raw),
            "ek_leaf_certificate_der_sha256": sha256(pem_der(chain[0])) ,
            "ek_public_spki_der_sha256": sha256(ek_der),
            "ak_public_pem_sha256": sha256(ak_pem),
            "ak_name_sha256": sha256(ak_name),
            "challenge_nonce_sha256": sha256(bytes.fromhex(args.challenge_nonce)),
            "credential_blob_sha256": sha256(credential),
            "activated_secret_sha256": sha256(activated),
            "openssl_sha256": args.openssl_sha256,
            "tpm2_readpublic_sha256": args.tpm2_readpublic_sha256,
            "tpm2_makecredential_sha256": args.tpm2_makecredential_sha256,
            "tpm2_activatecredential_sha256": args.tpm2_activatecredential_sha256,
            "ek_public_profile": {"type": ek_kind, "parameters": ek_group},
            "ak_public_profile": {"type": ak_kind, "parameters": ak_group},
            "activatecredential_secret_match": True,
        }
        canonical = json.dumps(provenance, sort_keys=True, separators=(",", ":")).encode("utf-8")
        activation_record_sha256 = sha256(DOMAIN_ACTIVATION + canonical)
        hardware_candidate = args.qualification_class == "hardware"
        report = {
            "schema": SCHEMA,
            "qualification_class": args.qualification_class,
            "hardware_backed_candidate": hardware_candidate,
            "activation_record_sha256": activation_record_sha256,
            "enrollment_entry": {
                "ak_public_pem_sha256": sha256(ak_pem),
                "hardware_backed": hardware_candidate,
                "enrollment_method": ENTRY_METHOD if hardware_candidate else "operator-pinned-software-or-unverified",
                "ek_certificate_chain_sha256": sha256(chain_raw) if hardware_candidate else None,
                "ek_activation_record_sha256": activation_record_sha256 if hardware_candidate else None,
                "revoked_at_unix_ms": None,
            },
            "provenance": provenance,
            "authority_action_required": "For hardware mode, review manufacturer-root approval and the full provenance, then sign the enrollment_entry using the dedicated tpm-ak-enrollment authority. For software-test mode, do not promote this entry to hardware-backed trust. This utility never installs or signs a trust manifest.",
        }
        return report


def main(argv: Iterable[str] | None = None) -> int:
    args = parse_args(argv)
    try:
        report = execute(args)
        encoded = json.dumps(report, sort_keys=True, indent=2).encode("utf-8") + b"\n"
        atomic_write(Path(args.output), encoded, force=args.force)
        print(f"EK/ActivateCredential enrollment report written: {Path(args.output).absolute()}")
        print(f"activation_record_sha256={report['activation_record_sha256']}")
        print(f"qualification_class={report['qualification_class']} hardware_backed_candidate={str(report['hardware_backed_candidate']).lower()}; final trust requires separate signed enrollment authority")
        return 0
    except (EnrollmentError, OSError, ValueError, subprocess.SubprocessError) as exc:
        print(f"KF22 EK enrollment failed closed: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
