#!/usr/bin/env python3
"""Verify a Kelson detached Ed25519 envelope against operator-pinned release keys.

The trust directory is provisioned out-of-band and contains one PEM public key
per key id (`<key_id>.pem`). Every key in this directory is implicitly assigned
to the `release` role. The release cannot introduce or replace trust material.

Files are opened without following final-component symlinks where the platform
supports it, checked by file descriptor, bounded in size, and copied to a
private temporary directory before OpenSSL consumes them. This avoids verifying
bytes different from those parsed or checked by this process.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import stat
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

KEY_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$")
MAX_ENVELOPE_BYTES = 16 * 1024
MAX_PAYLOAD_BYTES = 32 * 1024 * 1024
MAX_PUBLIC_KEY_BYTES = 64 * 1024
SUPPORTED_ASSETS = {
    "x86_64-unknown-linux-gnu": ("tar.gz", "kelson"),
    "aarch64-unknown-linux-gnu": ("tar.gz", "kelson"),
    "x86_64-unknown-linux-musl": ("tar.gz", "kelson"),
    "aarch64-unknown-linux-musl": ("tar.gz", "kelson"),
    "x86_64-apple-darwin": ("tar.gz", "kelson"),
    "aarch64-apple-darwin": ("tar.gz", "kelson"),
    "x86_64-pc-windows-msvc": ("zip", "kelson.exe"),
}


def fail(message: str) -> int:
    print(f"release-signature [!!]: {message}", file=sys.stderr)
    return 1


def unique_object(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON member: {key}")
        result[key] = value
    return result


def read_regular_file(path: Path, label: str, max_bytes: int) -> bytes:
    """Read one bounded regular file without following a final symlink."""
    before = path.lstat()
    if stat.S_ISLNK(before.st_mode) or not stat.S_ISREG(before.st_mode):
        raise ValueError(f"{label} must be a regular non-symlink file")
    if os.name == "posix" and before.st_mode & 0o022:
        raise ValueError(f"{label} must not be group- or world-writable")
    flags = os.O_RDONLY | getattr(os, "O_CLOEXEC", 0) | getattr(os, "O_NOFOLLOW", 0)
    descriptor = os.open(path, flags)
    try:
        after = os.fstat(descriptor)
        if not stat.S_ISREG(after.st_mode):
            raise ValueError(f"{label} changed to a non-regular file while opening")
        if (before.st_dev, before.st_ino) != (after.st_dev, after.st_ino):
            raise ValueError(f"{label} changed while opening")
        if after.st_size > max_bytes:
            raise ValueError(f"{label} exceeds the {max_bytes}-byte limit")
        with os.fdopen(descriptor, "rb", closefd=False) as stream:
            data = stream.read(max_bytes + 1)
        if len(data) > max_bytes:
            raise ValueError(f"{label} exceeds the {max_bytes}-byte limit")
        return data
    finally:
        os.close(descriptor)


def read_trust_directory(path: Path) -> Path:
    before = path.lstat()
    is_junction = getattr(path, "is_junction", lambda: False)()
    if stat.S_ISLNK(before.st_mode) or is_junction or not stat.S_ISDIR(before.st_mode):
        raise ValueError("pinned release trust root must be a real directory, not a symlink/junction")
    if os.name == "posix":
        if before.st_mode & 0o022:
            raise ValueError("pinned release trust root must not be group- or world-writable")
        flags = os.O_RDONLY | getattr(os, "O_CLOEXEC", 0) | getattr(os, "O_DIRECTORY", 0) | getattr(os, "O_NOFOLLOW", 0)
        descriptor = os.open(path, flags)
        try:
            after = os.fstat(descriptor)
            if not stat.S_ISDIR(after.st_mode) or (before.st_dev, before.st_ino) != (after.st_dev, after.st_ino):
                raise ValueError("pinned release trust root changed while opening")
        finally:
            os.close(descriptor)
    else:
        resolved = path.resolve(strict=True)
        after = resolved.stat()
        if not stat.S_ISDIR(after.st_mode) or (before.st_dev, before.st_ino) != (after.st_dev, after.st_ino):
            raise ValueError("pinned release trust root changed while resolving")
    return path.resolve(strict=True)



def validate_install_manifest_bytes(manifest_bytes: bytes) -> dict[str, Any]:
    """Parse the signed installer manifest strictly before installers consume it."""
    manifest = json.loads(manifest_bytes.decode("utf-8"), object_pairs_hook=unique_object)
    allowed = {"schema", "version", "tag", "channel", "features", "capabilities", "external_budget", "sbom", "assets"}
    required = {"schema", "version", "tag", "channel", "assets"}
    if not isinstance(manifest, dict) or not required.issubset(manifest) or not set(manifest).issubset(allowed):
        raise ValueError("installer manifest has missing or unknown top-level fields")
    if manifest.get("schema") != 1:
        raise ValueError("installer manifest schema must be 1")
    for field in ("version", "tag", "channel"):
        value = manifest.get(field)
        if not isinstance(value, str) or not value.strip():
            raise ValueError(f"installer manifest {field} must be a non-empty string")
    for field in ("version", "tag"):
        value = manifest[field]
        if not re.fullmatch(r"[0-9A-Za-z.+_-]+", value):
            raise ValueError(f"installer manifest {field} contains invalid characters")
    features = manifest.get("features", [])
    if not isinstance(features, list) or any(not isinstance(v, str) or not v.strip() for v in features) or len(set(features)) != len(features):
        raise ValueError("installer manifest features must be unique non-empty strings")
    capabilities = manifest.get("capabilities", {})
    if not isinstance(capabilities, dict):
        raise ValueError("installer manifest capabilities must be an object")
    for name, values in capabilities.items():
        if not isinstance(name, str) or not name.strip() or not isinstance(values, list) or any(not isinstance(v, str) or not v.strip() for v in values) or len(set(values)) != len(values):
            raise ValueError(f"installer manifest capability group {name!r} is invalid")
    budget = manifest.get("external_budget")
    if budget is not None:
        if not isinstance(budget, dict) or set(budget) != {"used", "budget"}:
            raise ValueError("installer manifest external_budget must contain exactly used and budget")
        if any(not isinstance(budget[k], int) or isinstance(budget[k], bool) or budget[k] < 0 for k in ("used", "budget")) or budget["used"] > budget["budget"]:
            raise ValueError("installer manifest external dependency budget is invalid or exceeded")

    sbom = manifest.get("sbom")
    if sbom is not None:
        if not isinstance(sbom, dict) or set(sbom) != {"file", "sha256"}:
            raise ValueError("installer manifest SBOM reference must contain exactly file and sha256")
        if not isinstance(sbom["file"], str) or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._+-]*", sbom["file"]):
            raise ValueError("installer manifest SBOM filename is unsafe")
        if not isinstance(sbom["sha256"], str) or not re.fullmatch(r"[0-9a-f]{64}", sbom["sha256"]):
            raise ValueError("installer manifest SBOM digest is malformed")

    assets = manifest.get("assets")
    if not isinstance(assets, list) or len(assets) != len(SUPPORTED_ASSETS):
        raise ValueError("installer manifest must contain the complete supported target matrix")
    seen_targets: set[str] = set()
    evidence_names = {"install-manifest.json"}
    if sbom is not None:
        if sbom["file"] in evidence_names:
            raise ValueError("installer manifest reuses an evidence filename")
        evidence_names.add(sbom["file"])
    for asset in assets:
        if not isinstance(asset, dict):
            raise ValueError("installer manifest asset must be an object")
        if not {"target", "kind", "url", "sha256", "size", "min_os", "binary"}.issubset(asset):
            raise ValueError("installer manifest asset is missing required fields")
        if not set(asset).issubset({"target", "kind", "url", "sha256", "size", "min_os", "binary", "capabilities"}):
            raise ValueError("installer manifest asset contains unknown fields")
        target = asset.get("target")
        if target not in SUPPORTED_ASSETS or target in seen_targets:
            raise ValueError(f"installer manifest has unsupported or duplicate target: {target!r}")
        seen_targets.add(target)
        kind, binary = SUPPORTED_ASSETS[target]
        if asset.get("kind") != kind or asset.get("binary") != binary:
            raise ValueError(f"installer manifest asset type/binary mismatch for {target}")
        name = f"kelson-{manifest['version']}-{target}.{kind}"
        url = asset.get("url")
        if not isinstance(url, str) or not (url.startswith("https://") or url.startswith("http://")) or any(ord(ch) < 32 or ch in " \"\\" for ch in url) or not url.endswith("/" + name):
            raise ValueError(f"installer manifest URL does not identify expected archive {name}")
        digest = asset.get("sha256")
        if not isinstance(digest, str) or not re.fullmatch(r"[0-9a-f]{64}", digest):
            raise ValueError(f"installer manifest archive digest is malformed for {target}")
        size = asset.get("size")
        if not isinstance(size, int) or isinstance(size, bool) or size <= 0:
            raise ValueError(f"installer manifest archive size is invalid for {target}")
        if not isinstance(asset.get("min_os"), str) or not asset["min_os"].strip():
            raise ValueError(f"installer manifest min_os is missing for {target}")
        asset_capabilities = asset.get("capabilities", [])
        if not isinstance(asset_capabilities, list) or any(not isinstance(v, str) or not v.strip() for v in asset_capabilities) or len(set(asset_capabilities)) != len(asset_capabilities):
            raise ValueError(f"installer manifest asset capabilities are invalid for {target}")
        if asset_capabilities and asset_capabilities != features:
            raise ValueError(f"installer manifest asset capabilities drift from features for {target}")
        if name in evidence_names:
            raise ValueError(f"installer manifest reuses evidence filename {name}")
        evidence_names.add(name)
    if seen_targets != set(SUPPORTED_ASSETS):
        raise ValueError("installer manifest does not cover every supported target")
    return manifest

def validate_slsa_subjects(statement_bytes: bytes, manifest_bytes: bytes) -> None:
    """Validate a signed SLSA v1 statement against the exact installer manifest.

    The statement must name the manifest, declared SBOM and every supported
    release archive exactly once. This prevents a valid signature over an
    unrelated or partial provenance document from authorizing installation.
    """
    statement = json.loads(statement_bytes.decode("utf-8"), object_pairs_hook=unique_object)
    manifest = validate_install_manifest_bytes(manifest_bytes)
    if not isinstance(statement, dict) or set(statement) != {"_type", "subject", "predicateType", "predicate"}:
        raise ValueError("SLSA statement must contain exactly _type, subject, predicateType and predicate")
    if statement.get("_type") != "https://in-toto.io/Statement/v1":
        raise ValueError("provenance is not an in-toto Statement v1 document")
    if statement.get("predicateType") != "https://slsa.dev/provenance/v1":
        raise ValueError("provenance is not SLSA v1")
    predicate = statement.get("predicate")
    if not isinstance(predicate, dict):
        raise ValueError("SLSA predicate must be an object")
    build_definition = predicate.get("buildDefinition")
    if not isinstance(build_definition, dict) or build_definition.get("buildType") != "https://kelson.dev/buildtypes/fused-release/v1":
        raise ValueError("SLSA provenance buildType is missing or unsupported")
    external = build_definition.get("externalParameters")
    internal = build_definition.get("internalParameters")
    dependencies = build_definition.get("resolvedDependencies")
    if not isinstance(external, dict) or not isinstance(internal, dict) or not isinstance(dependencies, list):
        raise ValueError("SLSA buildDefinition must include externalParameters, internalParameters and resolvedDependencies")
    if external.get("version") != manifest["version"] or external.get("tag") != manifest["tag"] or external.get("channel") != manifest["channel"]:
        raise ValueError("SLSA external release identity does not match the signed installer manifest")
    if external.get("features", []) != manifest.get("features", []) or external.get("capabilities", {}) != manifest.get("capabilities", {}):
        raise ValueError("SLSA external feature/capability declaration does not match the signed installer manifest")

    sbom = manifest.get("sbom")
    if not isinstance(sbom, dict):
        raise ValueError("signed installer manifest does not declare an SBOM")
    manifest_sha = hashlib.sha256(manifest_bytes).hexdigest()
    internal_manifest = internal.get("installManifest")
    internal_sbom = internal.get("sbom")
    if not isinstance(internal_manifest, dict) or internal_manifest.get("file") != "install-manifest.json" or internal_manifest.get("sha256") != manifest_sha:
        raise ValueError("SLSA internal install-manifest reference does not match the signed manifest")
    if not isinstance(internal_sbom, dict) or internal_sbom.get("file") != sbom["file"] or internal_sbom.get("sha256") != sbom["sha256"]:
        raise ValueError("SLSA internal SBOM reference does not match the signed manifest")
    dependency_map: dict[str, str] = {}
    for dependency in dependencies:
        if not isinstance(dependency, dict):
            raise ValueError("SLSA resolvedDependencies entries must be objects")
        name = dependency.get("name")
        digest = dependency.get("digest")
        if not isinstance(name, str) or not isinstance(digest, dict) or set(digest) != {"sha256"} or not isinstance(digest["sha256"], str):
            raise ValueError("SLSA resolvedDependencies entry is malformed")
        if dependency.get("uri") != f"file:{name}" or name in dependency_map:
            raise ValueError("SLSA resolvedDependencies contains a duplicate or mismatched URI")
        dependency_map[name] = digest["sha256"]
    if dependency_map != {"install-manifest.json": manifest_sha, sbom["file"]: sbom["sha256"]}:
        raise ValueError("SLSA resolvedDependencies do not match the signed manifest and SBOM")

    run_details = predicate.get("runDetails")
    if not isinstance(run_details, dict):
        raise ValueError("SLSA predicate has no runDetails object")
    builder = run_details.get("builder")
    metadata = run_details.get("metadata")
    byproducts = run_details.get("byproducts")
    if not isinstance(builder, dict) or not isinstance(builder.get("id"), str) or not builder["id"].strip():
        raise ValueError("SLSA runDetails has no builder identity")
    if not isinstance(metadata, dict) or any(not isinstance(metadata.get(field), str) or not metadata[field].strip() for field in ("invocationId", "startedOn", "finishedOn")):
        raise ValueError("SLSA runDetails metadata is incomplete")
    if not isinstance(byproducts, list):
        raise ValueError("SLSA runDetails byproducts must be an array")

    expected: dict[str, str] = {
        "install-manifest.json": manifest_sha,
        sbom["file"]: sbom["sha256"],
    }
    for asset in manifest["assets"]:
        name = f"kelson-{manifest['version']}-{asset['target']}.{asset['kind']}"
        expected[name] = asset["sha256"]

    subjects = statement.get("subject")
    if not isinstance(subjects, list):
        raise ValueError("in-toto subject must be an array")
    actual: dict[str, str] = {}
    for subject in subjects:
        if not isinstance(subject, dict) or set(subject) != {"name", "digest"}:
            raise ValueError("every in-toto subject must contain exactly name and digest")
        name = subject.get("name")
        digest_object = subject.get("digest")
        if not isinstance(name, str) or not name or not isinstance(digest_object, dict) or set(digest_object) != {"sha256"}:
            raise ValueError("in-toto subjects must have a name and exactly one sha256 digest")
        digest = digest_object.get("sha256")
        if not isinstance(digest, str) or not re.fullmatch(r"[0-9a-f]{64}", digest):
            raise ValueError(f"in-toto subject {name!r} has an invalid sha256 digest")
        if name in actual:
            raise ValueError(f"in-toto statement repeats subject {name!r}")
        actual[name] = digest
    if actual != expected:
        missing = sorted(name for name, digest in expected.items() if actual.get(name) != digest)
        unexpected = sorted(set(actual) - set(expected))
        raise ValueError(f"SLSA subject set does not match signed manifest (missing/mismatched={missing}, unexpected={unexpected})")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--signature", required=True, type=Path)
    parser.add_argument("--payload", required=True, type=Path)
    parser.add_argument("--trust-dir", required=True, type=Path)
    parser.add_argument("--slsa-manifest", type=Path, help="require the payload to be a complete SLSA v1 statement for this signed install manifest")
    parser.add_argument("--validate-install-manifest", action="store_true", help="validate the signed payload as a strict schema-1 installer manifest")
    args = parser.parse_args()

    try:
        envelope_bytes = read_regular_file(args.signature, "signature envelope", MAX_ENVELOPE_BYTES)
        payload_bytes = read_regular_file(args.payload, "signed payload", MAX_PAYLOAD_BYTES)
        trust_dir = read_trust_directory(args.trust_dir)
        envelope = json.loads(envelope_bytes.decode("utf-8"), object_pairs_hook=unique_object)
        if not isinstance(envelope, dict) or set(envelope) != {"alg", "key_id", "sig"}:
            return fail("signature envelope must contain exactly alg, key_id and sig")
        if envelope["alg"] != "ed25519":
            return fail("only Ed25519 release signatures are accepted")
        key_id = envelope["key_id"]
        signature_hex = envelope["sig"]
        if not isinstance(key_id, str) or not KEY_ID_RE.fullmatch(key_id):
            return fail("signature key_id is malformed")
        if not isinstance(signature_hex, str) or not re.fullmatch(r"[0-9a-fA-F]{128}", signature_hex):
            return fail("Ed25519 signature must be exactly 64 bytes of hexadecimal")

        public_key_path = trust_dir / f"{key_id}.pem"
        public_key_bytes = read_regular_file(public_key_path, "pinned release public key", MAX_PUBLIC_KEY_BYTES)

        with tempfile.TemporaryDirectory(prefix="kelson-release-signature-") as temp_dir:
            temp = Path(temp_dir)
            raw_signature = temp / "signature.bin"
            payload_copy = temp / "payload.bin"
            public_key_copy = temp / "public-key.pem"
            raw_signature.write_bytes(bytes.fromhex(signature_hex))
            payload_copy.write_bytes(payload_bytes)
            public_key_copy.write_bytes(public_key_bytes)

            check_key = subprocess.run(
                ["openssl", "pkey", "-pubin", "-in", str(public_key_copy), "-noout"],
                stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                check=False, text=True,
            )
            if check_key.returncode != 0:
                return fail("pinned public key is not a valid OpenSSL public-key document")

            result = subprocess.run(
                [
                    "openssl", "pkeyutl", "-verify", "-pubin", "-inkey", str(public_key_copy),
                    "-sigfile", str(raw_signature), "-rawin", "-in", str(payload_copy),
                ],
                stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                check=False, text=True,
            )
        if result.returncode != 0:
            return fail("Ed25519 signature verification failed")
        if args.validate_install_manifest:
            validate_install_manifest_bytes(payload_bytes)
            print("verified strict schema-1 installer manifest structure")
        if args.slsa_manifest is not None:
            manifest_bytes = read_regular_file(args.slsa_manifest, "signed installer manifest", MAX_PAYLOAD_BYTES)
            validate_slsa_subjects(payload_bytes, manifest_bytes)
            print("verified SLSA v1 provenance subject set against signed installer manifest")
        print(f"verified release signature: key_id={key_id}")
        return 0
    except (OSError, UnicodeError, json.JSONDecodeError, ValueError, subprocess.SubprocessError) as error:
        return fail(str(error))


if __name__ == "__main__":
    raise SystemExit(main())
