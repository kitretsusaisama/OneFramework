"""Unit tests for scripts/consumer_audit.py (ADR-P0-06).

Runs the audit against throwaway fixture workspaces in a temp dir, so the
detection logic is proven without depending on the real tree's migration state.
"""
import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE.parent / "consumer_audit.py"


def load_module():
    spec = importlib.util.spec_from_file_location("consumer_audit", SCRIPT)
    mod = importlib.util.module_from_spec(spec)
    sys.modules["consumer_audit"] = mod
    spec.loader.exec_module(mod)
    return mod


class ConsumerAuditTests(unittest.TestCase):
    def setUp(self):
        self.mod = load_module()
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        (self.root / "distribution.toml").write_text(
            'schema_version = 1\n'
            '[distribution]\npublic_package = "kelson"\n'
            '[classes]\npublic = ["kelson"]\n'
            'internal = ["keel-core", "adapters"]\n'
            'tooling = []\nfixtures = []\n'
            '[consumer]\nroots = ["app"]\n'
        )
        self.mod.ROOT = self.root

    def tearDown(self):
        self.tmp.cleanup()

    def _write(self, rel, text):
        p = self.root / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)

    def test_clean_facade_only_consumer_passes(self):
        self._write("app/Cargo.toml",
                    '[package]\nname="a"\n[dependencies]\nkelson = "1"\nserde = "1"\n')
        self.assertEqual(self.mod.main(), 0)

    def test_direct_internal_dep_fails(self):
        self._write("app/Cargo.toml",
                    '[package]\nname="a"\n[dependencies]\nkeel-core = { path="../x" }\n')
        self.assertEqual(self.mod.main(), 1)

    def test_workspace_inherited_rename_resolves_to_internal(self):
        self._write("app/Cargo.toml",
                    '[workspace]\nmembers=["sub"]\n'
                    '[workspace.dependencies]\n'
                    'db = { package = "adapters", path = "../crates/adapters" }\n')
        self._write("app/sub/Cargo.toml",
                    '[package]\nname="s"\n[dependencies]\ndb = { workspace = true }\n')
        self.assertEqual(self.mod.main(), 1)

    def test_renamed_direct_dep_resolves_to_internal(self):
        self._write("app/Cargo.toml",
                    '[package]\nname="a"\n[dependencies]\n'
                    'db = { package = "adapters", path = "../x" }\n')
        self.assertEqual(self.mod.main(), 1)


if __name__ == "__main__":
    unittest.main()
