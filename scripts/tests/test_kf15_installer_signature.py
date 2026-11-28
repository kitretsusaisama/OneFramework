from __future__ import annotations

import hashlib
import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
VERIFIER = ROOT / "install" / "verify-release-signature.py"


@unittest.skipUnless(shutil.which("openssl"), "OpenSSL is required for Ed25519 signature tests")
class InstallerSignatureTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.trust = self.root / "trust"
        self.trust.mkdir()
        self.private = self.root / "private.pem"
        self.public = self.trust / "release-test.pem"
        self.payload = self.root / "manifest.json"
        self.signature = self.root / "manifest.json.sig"
        self.payload.write_bytes(b'{"version":"1.2.3"}\n')
        subprocess.run(["openssl", "genpkey", "-algorithm", "ED25519", "-out", str(self.private)], check=True, capture_output=True)
        subprocess.run(["openssl", "pkey", "-in", str(self.private), "-pubout", "-out", str(self.public)], check=True, capture_output=True)
        self.sign_payload()

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def sign_payload(self) -> None:
        raw = self.root / "signature.bin"
        subprocess.run(["openssl", "pkeyutl", "-sign", "-rawin", "-inkey", str(self.private), "-in", str(self.payload), "-out", str(raw)], check=True, capture_output=True)
        self.signature.write_text(json.dumps({"alg": "ed25519", "key_id": "release-test", "sig": raw.read_bytes().hex()}), encoding="utf-8")

    def verify(self, slsa_manifest: Path | None = None, validate_install_manifest: bool = False) -> subprocess.CompletedProcess[str]:
        command = [sys.executable, str(VERIFIER), "--signature", str(self.signature), "--payload", str(self.payload), "--trust-dir", str(self.trust)]
        if slsa_manifest is not None:
            command += ["--slsa-manifest", str(slsa_manifest)]
        if validate_install_manifest:
            command += ["--validate-install-manifest"]
        return subprocess.run(command, text=True, capture_output=True, check=False)

    def create_slsa_release(self) -> Path:
        targets = {
            "x86_64-unknown-linux-gnu": ("tar.gz", "kelson"),
            "aarch64-unknown-linux-gnu": ("tar.gz", "kelson"),
            "x86_64-unknown-linux-musl": ("tar.gz", "kelson"),
            "aarch64-unknown-linux-musl": ("tar.gz", "kelson"),
            "x86_64-apple-darwin": ("tar.gz", "kelson"),
            "aarch64-apple-darwin": ("tar.gz", "kelson"),
            "x86_64-pc-windows-msvc": ("zip", "kelson.exe"),
        }
        sbom_name = "kelson-1.2.3.cdx.json"
        sbom_sha = hashlib.sha256(b"sbom fixture").hexdigest()
        assets = []
        subjects = [
            {"name": "install-manifest.json", "digest": {"sha256": "0" * 64}},
            {"name": sbom_name, "digest": {"sha256": sbom_sha}},
        ]
        for target, (kind, binary) in targets.items():
            name = f"kelson-1.2.3-{target}.{kind}"
            digest = hashlib.sha256(name.encode()).hexdigest()
            assets.append({
                "target": target,
                "kind": kind,
                "url": f"https://releases.example/{name}",
                "sha256": digest,
                "size": 123,
                "min_os": "supported",
                "binary": binary,
            })
            subjects.append({"name": name, "digest": {"sha256": digest}})
        manifest = {
            "schema": 1,
            "version": "1.2.3",
            "tag": "kelson-v1.2.3",
            "channel": "stable",
            "features": [],
            "capabilities": {},
            "external_budget": None,
            "sbom": {"file": sbom_name, "sha256": sbom_sha},
            "assets": assets,
        }
        manifest_bytes = json.dumps(manifest, separators=(",", ":"), sort_keys=True).encode()
        manifest_path = self.root / "install-manifest.json"
        manifest_path.write_bytes(manifest_bytes)
        subjects[0]["digest"]["sha256"] = hashlib.sha256(manifest_bytes).hexdigest()
        statement = {
            "_type": "https://in-toto.io/Statement/v1",
            "subject": subjects,
            "predicateType": "https://slsa.dev/provenance/v1",
            "predicate": {
                "buildDefinition": {
                    "buildType": "https://kelson.dev/buildtypes/fused-release/v1",
                    "externalParameters": {
                        "version": manifest["version"], "tag": manifest["tag"], "channel": manifest["channel"],
                        "features": manifest["features"], "capabilities": manifest["capabilities"],
                    },
                    "internalParameters": {
                        "installManifest": {"file": "install-manifest.json", "sha256": hashlib.sha256(manifest_bytes).hexdigest()},
                        "sbom": {"file": sbom_name, "sha256": sbom_sha},
                    },
                    "resolvedDependencies": [
                        {"name": "install-manifest.json", "uri": "file:install-manifest.json", "digest": {"sha256": hashlib.sha256(manifest_bytes).hexdigest()}},
                        {"name": sbom_name, "uri": f"file:{sbom_name}", "digest": {"sha256": sbom_sha}},
                    ],
                },
                "runDetails": {
                    "builder": {"id": "https://builder.example/ci"},
                    "metadata": {"invocationId": "fixture-1", "startedOn": "2026-01-01T00:00:00Z", "finishedOn": "2026-01-01T00:00:01Z"},
                    "byproducts": [],
                },
            },
        }
        self.payload.write_text(json.dumps(statement, separators=(",", ":")), encoding="utf-8")
        self.sign_payload()
        return manifest_path

    def test_valid_release_manifest_signature_passes(self) -> None:
        result = self.verify()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("release-test", result.stdout)

    def test_payload_tampering_is_rejected(self) -> None:
        self.payload.write_bytes(b'{"version":"9.9.9"}\n')
        self.assertNotEqual(self.verify().returncode, 0)

    def test_duplicate_envelope_json_members_are_rejected(self) -> None:
        data = json.loads(self.signature.read_text())
        self.signature.write_text(json.dumps(data)[:-1] + ', "alg":"ed25519"}')
        self.assertNotEqual(self.verify().returncode, 0)

    def test_wrong_algorithm_is_rejected(self) -> None:
        data = json.loads(self.signature.read_text())
        data["alg"] = "rsa-pss"
        self.signature.write_text(json.dumps(data))
        self.assertNotEqual(self.verify().returncode, 0)

    def test_key_id_path_traversal_is_rejected(self) -> None:
        data = json.loads(self.signature.read_text())
        data["key_id"] = "../release-test"
        self.signature.write_text(json.dumps(data))
        self.assertNotEqual(self.verify().returncode, 0)


    def test_symlink_payload_is_rejected(self) -> None:
        self.payload.unlink()
        outside = self.root / "outside-payload.json"
        outside.write_bytes(b'{"version":"1.2.3"}\n')
        self.payload.symlink_to(outside)
        self.assertNotEqual(self.verify().returncode, 0)

    def test_symlink_signature_is_rejected(self) -> None:
        self.signature.unlink()
        outside = self.root / "outside-signature.json"
        outside.write_text('{"alg":"ed25519","key_id":"release-test","sig":"' + '00' * 64 + '"}')
        self.signature.symlink_to(outside)
        self.assertNotEqual(self.verify().returncode, 0)

    def test_world_writable_pinned_key_is_rejected(self) -> None:
        self.public.chmod(0o666)
        self.assertNotEqual(self.verify().returncode, 0)

    def test_symlink_trust_directory_is_rejected(self) -> None:
        alias = self.root / "trust-alias"
        alias.symlink_to(self.trust, target_is_directory=True)
        result = subprocess.run(
            [sys.executable, str(VERIFIER), "--signature", str(self.signature),
             "--payload", str(self.payload), "--trust-dir", str(alias)],
            text=True, capture_output=True, check=False,
        )
        self.assertNotEqual(result.returncode, 0)

    def test_symlink_trust_key_is_rejected(self) -> None:
        self.public.unlink()
        outside = self.root / "outside.pem"
        subprocess.run(["openssl", "pkey", "-in", str(self.private), "-pubout", "-out", str(outside)], check=True, capture_output=True)
        self.public.symlink_to(outside)
        self.assertNotEqual(self.verify().returncode, 0)

    def test_complete_slsa_subject_set_passes(self) -> None:
        manifest = self.create_slsa_release()
        result = self.verify(manifest)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("provenance subject set", result.stdout)

    def test_strict_signed_install_manifest_validation_passes(self) -> None:
        manifest = self.create_slsa_release()
        self.payload.write_bytes(manifest.read_bytes())
        self.sign_payload()
        result = self.verify(validate_install_manifest=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("strict schema-1 installer manifest", result.stdout)

    def test_strict_install_manifest_rejects_duplicate_json_members(self) -> None:
        manifest = self.create_slsa_release()
        raw = manifest.read_text(encoding="utf-8").replace('"schema":1', '"schema":1,"schema":1', 1)
        self.payload.write_text(raw, encoding="utf-8")
        self.sign_payload()
        self.assertNotEqual(self.verify(validate_install_manifest=True).returncode, 0)

    def test_strict_install_manifest_rejects_incomplete_target_matrix(self) -> None:
        manifest = self.create_slsa_release()
        value = json.loads(manifest.read_text(encoding="utf-8"))
        value["assets"].pop()
        self.payload.write_text(json.dumps(value, separators=(",", ":")), encoding="utf-8")
        self.sign_payload()
        self.assertNotEqual(self.verify(validate_install_manifest=True).returncode, 0)

    def test_slsa_missing_one_platform_archive_is_rejected(self) -> None:
        manifest = self.create_slsa_release()
        statement = json.loads(self.payload.read_text())
        statement["subject"].pop()
        self.payload.write_text(json.dumps(statement, separators=(",", ":")))
        self.sign_payload()
        self.assertNotEqual(self.verify(manifest).returncode, 0)

    def test_slsa_duplicate_subject_is_rejected(self) -> None:
        manifest = self.create_slsa_release()
        statement = json.loads(self.payload.read_text())
        statement["subject"].append(statement["subject"][0])
        self.payload.write_text(json.dumps(statement, separators=(",", ":")))
        self.sign_payload()
        self.assertNotEqual(self.verify(manifest).returncode, 0)

    def test_slsa_unsupported_build_type_is_rejected(self) -> None:
        manifest = self.create_slsa_release()
        statement = json.loads(self.payload.read_text())
        statement["predicate"]["buildDefinition"]["buildType"] = "https://attacker.example/other"
        self.payload.write_text(json.dumps(statement, separators=(",", ":")))
        self.sign_payload()
        self.assertNotEqual(self.verify(manifest).returncode, 0)

    def test_slsa_statement_with_unexpected_subject_is_rejected(self) -> None:
        manifest = self.create_slsa_release()
        statement = json.loads(self.payload.read_text())
        statement["subject"].append({"name": "attacker.bin", "digest": {"sha256": "a" * 64}})
        self.payload.write_text(json.dumps(statement, separators=(",", ":")))
        self.sign_payload()
        self.assertNotEqual(self.verify(manifest).returncode, 0)


if __name__ == "__main__":
    unittest.main()
