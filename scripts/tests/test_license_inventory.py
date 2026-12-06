"""Unit tests for scripts/license_inventory.py SPDX evaluation.

The permissibility decision is a legal/shipping path, so the parser is tested
against the expression shapes real crates actually declare.
"""
import importlib.util
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE.parent / "license_inventory.py"


def load_module():
    spec = importlib.util.spec_from_file_location("license_inventory", SCRIPT)
    mod = importlib.util.module_from_spec(spec)
    sys.modules["license_inventory"] = mod
    spec.loader.exec_module(mod)
    return mod


class LicenseInventoryTests(unittest.TestCase):
    def setUp(self):
        self.mod = load_module()

    def test_simple_permissive(self):
        for e in ("MIT", "Apache-2.0", "BSD-3-Clause", "ISC", "Zlib"):
            self.assertTrue(self.mod.is_permissive(e), e)

    def test_or_is_permissive_if_any_side_is(self):
        self.assertTrue(self.mod.is_permissive("MIT OR Apache-2.0"))
        self.assertTrue(self.mod.is_permissive("Apache-2.0 OR ISC OR MIT"))
        # a copyleft alternative does not taint a permissive one
        self.assertTrue(self.mod.is_permissive("MIT OR Apache-2.0 OR LGPL-2.1-or-later"))
        self.assertFalse(self.mod.is_suspect("MIT OR Apache-2.0 OR LGPL-2.1-or-later"))

    def test_and_requires_all_permissive(self):
        self.assertTrue(self.mod.is_permissive("MIT AND BSD-3-Clause"))
        self.assertTrue(self.mod.is_permissive("Apache-2.0 AND ISC"))
        self.assertFalse(self.mod.is_permissive("MIT AND GPL-3.0-only"))

    def test_legacy_slash_form_means_or(self):
        self.assertTrue(self.mod.is_permissive("MIT/Apache-2.0"))
        self.assertTrue(self.mod.is_permissive("Apache-2.0/MIT"))

    def test_copyleft_alone_is_suspect(self):
        self.assertFalse(self.mod.is_permissive("GPL-3.0-only"))
        self.assertTrue(self.mod.is_suspect("GPL-3.0-only"))
        self.assertFalse(self.mod.is_permissive(""))

    def test_real_external_set_is_clean(self):
        # The shipped dependency set must have no missing / no copyleft-only.
        import subprocess
        out = subprocess.run(
            [sys.executable, "-I", str(SCRIPT)],
            capture_output=True, text=True, cwd=str(SCRIPT.parent.parent),
        )
        self.assertEqual(out.returncode, 0, out.stdout + out.stderr)
        self.assertIn("missing=0", out.stdout)
        self.assertIn("non_permissive=0", out.stdout)


if __name__ == "__main__":
    unittest.main()
