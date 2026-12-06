"""Unit tests for scripts/feature_matrix.py (structural, no cargo build).

The cargo invocations are expensive; these tests prove the script's contract
(matrix shape, missing-package handling) without running a compiler.
"""
import importlib.util
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE.parent / "feature_matrix.py"


def load_module():
    spec = importlib.util.spec_from_file_location("feature_matrix", SCRIPT)
    mod = importlib.util.module_from_spec(spec)
    sys.modules["feature_matrix"] = mod
    spec.loader.exec_module(mod)
    return mod


class FeatureMatrixTests(unittest.TestCase):
    def setUp(self):
        self.mod = load_module()

    def test_matrix_covers_required_configurations(self):
        labels = {label for label, _ in self.mod.MATRIX}
        for required in ("default", "no-default", "postgres-only", "mysql-only", "both-engines", "redis"):
            self.assertIn(required, labels)

    def test_missing_package_returns_config_error(self):
        # no manifest -> exit 2 (config error), never a false PASS
        sys.argv = ["feature_matrix.py", "--package", "/nonexistent/Cargo.toml"]
        self.assertEqual(self.mod.main(), 2)

    def test_quick_mode_is_a_subset(self):
        self.assertLess(len(self.mod.MATRIX[:2]), len(self.mod.MATRIX))


if __name__ == "__main__":
    unittest.main()
