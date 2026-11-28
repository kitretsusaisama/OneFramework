#!/usr/bin/env python3
"""Self-tests for KF22 EK chain and ActivateCredential enrollment client.

The TPM commands are replaced by bounded fake executables in these tests. The
suite proves parser, policy, key-match and secret-match behavior only; it is not
hardware TPM qualification.
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import os
import tempfile
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from subprocess import check_output

try:
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import rsa
    from cryptography.x509.oid import NameOID, ObjectIdentifier
except ImportError:  # pragma: no cover - CI installs the pinned test dependency
    x509 = None

import kf22_tpm2_ek_enroll as enroll


def pem_private_key(key) -> bytes:
    return key.private_bytes(
        serialization.Encoding.PEM,
        serialization.PrivateFormat.PKCS8,
        serialization.NoEncryption(),
    )


def pem_public_key(key) -> bytes:
    return key.public_key().public_bytes(
        serialization.Encoding.PEM,
        serialization.PublicFormat.SubjectPublicKeyInfo,
    )


def build_ca(now: datetime):
    key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "KF22 Approved TPM EK Test Root")])
    cert = (
        x509.CertificateBuilder()
        .subject_name(name).issuer_name(name).public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - timedelta(days=1)).not_valid_after(now + timedelta(days=365))
        .add_extension(x509.BasicConstraints(ca=True, path_length=1), critical=True)
        .add_extension(x509.KeyUsage(
            digital_signature=True, content_commitment=False, key_encipherment=False,
            data_encipherment=False, key_agreement=False, key_cert_sign=True,
            crl_sign=True, encipher_only=None, decipher_only=None,
        ), critical=True)
        .add_extension(x509.SubjectKeyIdentifier.from_public_key(key.public_key()), critical=False)
        .sign(key, hashes.SHA256())
    )
    return key, cert


def build_ek_cert(ca_key, ca_cert, ek_key, now: datetime, *, include_san: bool = True, include_aki: bool = True, critical_basic: bool = True, critical_usage: bool = True):
    attributes = [
        x509.NameAttribute(ObjectIdentifier("2.23.133.2.1"), "id:49424D00"),
        x509.NameAttribute(ObjectIdentifier("2.23.133.2.2"), "KF22 Test TPM"),
        x509.NameAttribute(ObjectIdentifier("2.23.133.2.3"), "1.0"),
    ]
    builder = (
        x509.CertificateBuilder()
        .subject_name(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "KF22 Test EK")]))
        .issuer_name(ca_cert.subject).public_key(ek_key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - timedelta(days=1)).not_valid_after(now + timedelta(days=30))
        .add_extension(x509.BasicConstraints(ca=False, path_length=None), critical=critical_basic)
        .add_extension(x509.KeyUsage(
            digital_signature=False, content_commitment=False, key_encipherment=True,
            data_encipherment=False, key_agreement=False, key_cert_sign=False,
            crl_sign=False, encipher_only=None, decipher_only=None,
        ), critical=critical_usage)
        .add_extension(x509.ExtendedKeyUsage([ObjectIdentifier("2.23.133.8.1")]), critical=False)
        .add_extension(x509.SubjectKeyIdentifier.from_public_key(ek_key.public_key()), critical=False)
    )
    if include_aki:
        builder = builder.add_extension(x509.AuthorityKeyIdentifier.from_issuer_public_key(ca_key.public_key()), critical=False)
    if include_san:
        builder = builder.add_extension(
            x509.SubjectAlternativeName([x509.DirectoryName(x509.Name(attributes))]), critical=False
        )
    return builder.sign(ca_key, hashes.SHA256())


@unittest.skipIf(x509 is None, "cryptography package is required for X.509 test fixtures")
class EkEnrollmentTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="kf22-ek-enroll-tests-")
        self.root = Path(self.temp.name)
        os.chmod(self.root, 0o700)
        self.now = datetime.now(timezone.utc).replace(tzinfo=None)
        self.now_ms = int(self.now.replace(tzinfo=timezone.utc).timestamp() * 1000)
        self.ca_key, self.ca_cert = build_ca(self.now)
        self.ek_key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        self.ak_key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        self.leaf = build_ek_cert(self.ca_key, self.ca_cert, self.ek_key, self.now)
        self._write("chain.pem", self.leaf.public_bytes(serialization.Encoding.PEM))
        self._write("roots.pem", self.ca_cert.public_bytes(serialization.Encoding.PEM))
        self._write("ek.pem", pem_public_key(self.ek_key))
        self._write("ak.pem", pem_public_key(self.ak_key))
        self._write("ek.ctx", b"simulated-ek-context")
        self._write("ak.ctx", b"simulated-ak-context")
        self._write("ak.name", b"\x00\x0b" + bytes(range(32)))
        self.openssl = Path(check_output(["/bin/sh", "-c", "command -v openssl"], text=True).strip()).resolve()
        self.tools = {
            "openssl": self.openssl,
            "readpublic": self._tool("fake-tpm2-readpublic", self._readpublic_script()),
            "makecredential": self._tool("fake-tpm2-makecredential", self._makecredential_script()),
            "activatecredential": self._tool("fake-tpm2-activatecredential", self._activatecredential_script()),
        }
        self.digests = {key: enroll.sha256(path.read_bytes()) for key, path in self.tools.items()}

    def tearDown(self):
        self.temp.cleanup()

    def _write(self, name: str, data: bytes) -> Path:
        path = self.root / name
        path.write_bytes(data)
        os.chmod(path, 0o600)
        return path

    def _tool(self, name: str, code: str) -> Path:
        path = self.root / name
        path.write_text("#!/usr/bin/python3\n" + code)
        os.chmod(path, 0o700)
        return path

    def _readpublic_script(self) -> str:
        ek = base64.b64encode(self._read("ek.pem")).decode()
        ak = base64.b64encode(self._read("ak.pem")).decode()
        name = base64.b64encode(self._read("ak.name")).decode()
        return f'''import base64, pathlib, sys\na=sys.argv[1:]\ndef v(k): return a[a.index(k)+1]\nctx=v("-c")\nout=pathlib.Path(v("-o"))\nout.write_bytes(base64.b64decode({ek!r} if ctx == "0x81010001" else {ak!r}))\nif "-n" in a: pathlib.Path(v("-n")).write_bytes(base64.b64decode({name!r}))\n'''

    def _makecredential_script(self) -> str:
        return '''import pathlib, sys\na=sys.argv[1:]\ndef v(k): return a[a.index(k)+1]\npathlib.Path(v("-o")).write_bytes(pathlib.Path(v("-s")).read_bytes())\n'''

    def _activatecredential_script(self, *, mismatch: bool = False) -> str:
        if mismatch:
            return '''import pathlib, sys\na=sys.argv[1:]\npathlib.Path(a[a.index("-o")+1]).write_bytes(b"wrong-activated-secret")\n'''
        return '''import pathlib, sys\na=sys.argv[1:]\ndef v(k): return a[a.index(k)+1]\npathlib.Path(v("-o")).write_bytes(pathlib.Path(v("-i")).read_bytes())\n'''

    def _read(self, name: str) -> bytes:
        return (self.root / name).read_bytes()

    def _args(self, *, chain: str = "chain.pem", output: str = "report.json") -> argparse.Namespace:
        return argparse.Namespace(
            ek_certificate_chain=str(self.root / chain),
            manufacturer_trust_anchors=str(self.root / "roots.pem"),
            manufacturer_roots_review_ref="KF22-SWTPM-TEST-ONLY", qualification_class="software-test", ek_context="0x81010001",
            ak_context="0x81010002", ak_auth_file=None, ek_auth_file=None, openssl=str(self.tools["openssl"]),
            openssl_sha256=self.digests["openssl"], tpm2_readpublic=str(self.tools["readpublic"]),
            tpm2_readpublic_sha256=self.digests["readpublic"], tpm2_makecredential=str(self.tools["makecredential"]),
            tpm2_makecredential_sha256=self.digests["makecredential"],
            tpm2_activatecredential=str(self.tools["activatecredential"]),
            tpm2_activatecredential_sha256=self.digests["activatecredential"],
            challenge_nonce="ab" * 32, tcti=None, now_unix_ms=self.now_ms,
            output=str(self.root / output), force=False,
        )

    def test_valid_chain_public_key_match_and_activation_produce_candidate(self):
        report = enroll.execute(self._args())
        self.assertFalse(report["hardware_backed_candidate"], "test fixtures must never be promoted to hardware-backed trust")
        self.assertFalse(report["enrollment_entry"]["hardware_backed"])
        self.assertEqual(report["enrollment_entry"]["enrollment_method"], "operator-pinned-software-or-unverified")
        self.assertIsNone(report["enrollment_entry"]["ek_certificate_chain_sha256"])
        self.assertTrue(report["provenance"]["activatecredential_secret_match"])
        self.assertEqual(report["provenance"]["challenge_nonce_sha256"], report["provenance"]["activated_secret_sha256"])
        self.assertEqual(report["provenance"]["ek_certificate_chain_sha256"], enroll.sha256(self._read("chain.pem")))
        self.assertEqual(len(report["activation_record_sha256"]), 64)

    def test_hardware_candidate_requires_explicit_production_class_and_review_reference(self):
        args = self._args()
        args.qualification_class = "hardware"
        args.manufacturer_roots_review_ref = "SEC-CHANGE-2026-001"
        report = enroll.execute(args)
        self.assertTrue(report["hardware_backed_candidate"])
        self.assertTrue(report["enrollment_entry"]["hardware_backed"])
        self.assertEqual(report["enrollment_entry"]["enrollment_method"], enroll.ENTRY_METHOD)
        args.manufacturer_roots_review_ref = "KF22-SWTPM-TEST-ONLY"
        with self.assertRaises(enroll.EnrollmentError):
            enroll.execute(args)

    def test_wrong_tpm_ek_public_key_fails_even_with_valid_certificate_chain(self):
        other = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        self._write("wrong-ek.pem", pem_public_key(other))
        # Point the readpublic shim's EK fixture at a different public key.
        self.tools["readpublic"].write_text("#!/usr/bin/python3\n" + self._readpublic_script().replace(base64.b64encode(self._read("ek.pem")).decode(), base64.b64encode(self._read("wrong-ek.pem")).decode()))
        os.chmod(self.tools["readpublic"], 0o700)
        self.digests["readpublic"] = enroll.sha256(self.tools["readpublic"].read_bytes())
        with self.assertRaises(enroll.EnrollmentError):
            enroll.execute(self._args())

    def test_activatecredential_secret_mismatch_fails(self):
        path = self._tool("fake-tpm2-activatecredential", self._activatecredential_script(mismatch=True))
        self.tools["activatecredential"] = path
        self.digests["activatecredential"] = enroll.sha256(path.read_bytes())
        with self.assertRaises(enroll.EnrollmentError):
            enroll.execute(self._args())

    def test_certificate_missing_required_tpm_san_fails(self):
        bad_leaf = build_ek_cert(self.ca_key, self.ca_cert, self.ek_key, self.now, include_san=False)
        self._write("bad-chain.pem", bad_leaf.public_bytes(serialization.Encoding.PEM))
        with self.assertRaises(enroll.EnrollmentError):
            enroll.execute(self._args(chain="bad-chain.pem"))

    def test_missing_authority_key_identifier_fails(self):
        bad_leaf = build_ek_cert(self.ca_key, self.ca_cert, self.ek_key, self.now, include_aki=False)
        self._write("bad-aki-chain.pem", bad_leaf.public_bytes(serialization.Encoding.PEM))
        with self.assertRaises(enroll.EnrollmentError):
            enroll.execute(self._args(chain="bad-aki-chain.pem"))

    def test_noncritical_basic_constraints_and_key_usage_fail(self):
        for name, kwargs in [
            ("noncritical-basic.pem", {"critical_basic": False}),
            ("noncritical-usage.pem", {"critical_usage": False}),
        ]:
            bad_leaf = build_ek_cert(self.ca_key, self.ca_cert, self.ek_key, self.now, **kwargs)
            self._write(name, bad_leaf.public_bytes(serialization.Encoding.PEM))
            with self.subTest(name=name), self.assertRaises(enroll.EnrollmentError):
                enroll.execute(self._args(chain=name))

    def test_untrusted_manufacturer_root_fails_chain_validation(self):
        other_key, other_ca = build_ca(self.now)
        self._write("other-roots.pem", other_ca.public_bytes(serialization.Encoding.PEM))
        args = self._args()
        args.manufacturer_trust_anchors = str(self.root / "other-roots.pem")
        with self.assertRaises(enroll.EnrollmentError):
            enroll.execute(args)

    def test_canonical_pem_bundle_rejects_junk_and_duplicates(self):
        leaf = self._read("chain.pem")
        with self.assertRaises(enroll.EnrollmentError):
            enroll.split_pem_certificates(leaf + b"not-a-certificate", "chain", minimum=1, maximum=8)
        with self.assertRaises(enroll.EnrollmentError):
            enroll.split_pem_certificates(leaf + leaf, "chain", minimum=1, maximum=8)

    def test_pinned_tool_replacement_is_detected(self):
        args = self._args()
        target = self.tools["readpublic"]
        target.write_text("#!/usr/bin/python3\nraise SystemExit('replaced')\n")
        os.chmod(target, 0o700)
        with self.assertRaises(enroll.EnrollmentError):
            enroll.execute(args)

    def test_output_is_private_and_no_secret_is_serialized(self):
        report = enroll.execute(self._args())
        output = self.root / "report.json"
        enroll.atomic_write(output, __import__("json").dumps(report).encode(), force=False)
        self.assertEqual(output.stat().st_mode & 0o777, 0o600)
        raw = output.read_bytes()
        self.assertNotIn(b"credential-secret", raw)
        self.assertNotIn(b"activated-secret.bin", raw)


if __name__ == "__main__":
    unittest.main(verbosity=2)
