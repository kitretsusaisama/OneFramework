from __future__ import annotations

import importlib.util
import tempfile
import unittest
import sys
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "kf00_repo_audit.py"
SPEC = importlib.util.spec_from_file_location("kf00_repo_audit", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
AUDIT = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = AUDIT
SPEC.loader.exec_module(AUDIT)


class RepositoryAuditTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory(prefix="kf00-audit-")
        self.root = Path(self.temp.name)
        (self.root / "crates" / "core").mkdir(parents=True)
        (self.root / "crates" / "dep").mkdir(parents=True)
        (self.root / "README.md").write_text("# Test workspace\n", encoding="utf-8")
        (self.root / "rust-toolchain.toml").write_text(
            '[toolchain]\nchannel = "1.92.0"\n', encoding="utf-8"
        )
        (self.root / "Cargo.toml").write_text(
            """[workspace]
resolver = "2"
members = ["crates/core", "crates/dep"]
exclude = ["templates/sample"]

[workspace.package]
version = "0.1.0"
rust-version = "1.92"
readme = "README.md"

[workspace.dependencies]
dep = { path = "crates/dep" }
""",
            encoding="utf-8",
        )
        (self.root / "crates" / "core" / "Cargo.toml").write_text(
            """[package]
name = "core"
version.workspace = true
readme.workspace = true

[dependencies]
dep = { workspace = true }
""",
            encoding="utf-8",
        )
        (self.root / "crates" / "dep" / "Cargo.toml").write_text(
            """[package]
name = "dep"
version.workspace = true
readme.workspace = true
""",
            encoding="utf-8",
        )
        (self.root / "Cargo.lock").write_text(
            """version = 4

[[package]]
name = "core"
version = "0.1.0"

[[package]]
name = "dep"
version = "0.1.0"
""",
            encoding="utf-8",
        )

    def tearDown(self) -> None:
        self.temp.cleanup()

    def audit(self):
        return AUDIT.audit_repository(self.root)

    def test_clean_workspace_passes_static_integrity(self) -> None:
        result = self.audit()
        self.assertEqual(result.status, "PASS", [f.message for f in result.blockers])

    def test_missing_declared_member_is_blocker(self) -> None:
        manifest = self.root / "Cargo.toml"
        manifest.write_text(
            manifest.read_text(encoding="utf-8").replace(
                '"crates/dep"]', '"crates/dep", "crates/missing"]'
            ),
            encoding="utf-8",
        )
        result = self.audit()
        self.assertIn("KF00-004", {f.code for f in result.blockers})

    def test_missing_path_dependency_is_blocker(self) -> None:
        manifest = self.root / "Cargo.toml"
        manifest.write_text(
            manifest.read_text(encoding="utf-8").replace(
                'path = "crates/dep"', 'path = "crates/not-there"'
            ),
            encoding="utf-8",
        )
        result = self.audit()
        self.assertIn("KF00-011", {f.code for f in result.blockers})

    def test_orphan_local_lock_package_is_blocker(self) -> None:
        lock = self.root / "Cargo.lock"
        lock.write_text(
            lock.read_text(encoding="utf-8")
            + '\n[[package]]\nname = "ghost"\nversion = "0.1.0"\n',
            encoding="utf-8",
        )
        result = self.audit()
        self.assertIn("KF00-019", {f.code for f in result.blockers})

    def test_excluded_template_placeholders_are_not_treated_as_cargo_manifests(self) -> None:
        template = self.root / "templates" / "sample"
        template.mkdir(parents=True)
        (template / "Cargo.toml").write_text(
            "[package]\nname = \"__PROJECT_CRATE__\"\n[dependencies]\n__KELSON_DEPENDENCY__\n",
            encoding="utf-8",
        )
        result = self.audit()
        self.assertEqual(result.status, "PASS", [f.message for f in result.blockers])
        self.assertIn("templates/sample/Cargo.toml", result.facts["expected_template_manifests"])

    def test_workspace_toolchain_mismatch_is_blocker(self) -> None:
        toolchain = self.root / "rust-toolchain.toml"
        toolchain.write_text('[toolchain]\nchannel = "1.91.0"\n', encoding="utf-8")
        result = self.audit()
        self.assertIn("KF00-023", {f.code for f in result.blockers})

    def test_local_dependency_package_name_mismatch_is_blocker(self) -> None:
        manifest = self.root / "Cargo.toml"
        manifest.write_text(
            manifest.read_text(encoding="utf-8").replace(
                'dep = { path = "crates/dep" }',
                'dep = { package = "wrong-name", path = "crates/dep" }',
            ),
            encoding="utf-8",
        )
        result = self.audit()
        self.assertIn("KF00-013", {f.code for f in result.blockers})

    def test_unexpected_invalid_manifest_is_blocker(self) -> None:
        bad = self.root / "crates" / "dep" / "Cargo.toml"
        bad.write_text("[package\nname = \"dep\"", encoding="utf-8")
        result = self.audit()
        self.assertIn("KF00-010", {f.code for f in result.blockers})

    def test_missing_package_readme_is_blocker(self) -> None:
        manifest = self.root / "crates" / "core" / "Cargo.toml"
        text = manifest.read_text(encoding="utf-8").replace(
            "readme.workspace = true", 'readme = "MISSING.md"'
        )
        manifest.write_text(text, encoding="utf-8")
        result = self.audit()
        self.assertIn("KF00-015", {f.code for f in result.blockers})


if __name__ == "__main__":
    unittest.main(verbosity=2)
