from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from kf15_release_guard import audit_repository


class Kf15ReleaseGuardTests(unittest.TestCase):
    def test_source_contracts_are_present(self):
        report = audit_repository(ROOT)
        self.assertEqual(report["checks_failed"], 0, report)
        self.assertEqual(report["overall_status"], "SOURCE_CONTRACTS_PASS")

    def test_windows_installer_requires_provenance_by_default(self):
        source = (ROOT / "install/install.ps1").read_text(encoding="utf-8")
        self.assertIn("$RequireProvenance = $true", source)
        self.assertIn("'0' { $RequireProvenance = $false }", source)

    def test_runtime_claims_remain_unrun_until_native_and_platform_gates_execute(self):
        report = audit_repository(ROOT)
        self.assertEqual(report["native_rust"], "NOT_RUN")
        self.assertEqual(report["live_signing_kms"], "NOT_RUN")
        self.assertEqual(report["platform_install_uninstall"], "NOT_RUN")

    def test_all_declared_schemas_exist_and_parse(self):
        for name in (
            "release-manifest.schema.json",
            "install-manifest.schema.json",
            "signature-envelope.schema.json",
            "channel-promotion.schema.json",
            "uninstall-ownership.schema.json",
            "sbom-policy.schema.json",
        ):
            import json
            path = ROOT / "specs/release" / name
            schema = json.loads(path.read_text(encoding="utf-8"))
            self.assertIsInstance(schema, dict)
            try:
                import jsonschema
            except ImportError:
                continue
            jsonschema.Draft202012Validator.check_schema(schema)

    def test_sha256_schemas_require_canonical_lowercase_hex(self):
        import json
        for name in (
            "release-manifest.schema.json",
            "install-manifest.schema.json",
            "channel-promotion.schema.json",
            "uninstall-ownership.schema.json",
        ):
            schema = json.loads((ROOT / "specs/release" / name).read_text(encoding="utf-8"))
            self.assertEqual(schema["$defs"]["sha256"]["pattern"], "^[a-f0-9]{64}$", name)



if __name__ == "__main__":
    unittest.main()
