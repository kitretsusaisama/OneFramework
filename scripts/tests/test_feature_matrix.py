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

    def test_supported_matrix_covers_shipped_configs(self):
        labels = {label for label, _ in self.mod.SUPPORTED}
        for required in ("default", "engine-free", "+redis", "+realtime", "+serving-bridge", "full-ish"):
            self.assertIn(required, labels)

    def test_engine_optional_configs_are_known_unsupported_not_gated(self):
        # These must NOT be in SUPPORTED: the fused crate needs both engines.
        supported = {label for label, _ in self.mod.SUPPORTED}
        for label, _ in self.mod.KNOWN_UNSUPPORTED:
            self.assertNotIn(label, supported)

    def test_missing_package_returns_config_error(self):
        # no manifest -> exit 2 (config error), never a false PASS
        sys.argv = ["feature_matrix.py", "--package", "/nonexistent/Cargo.toml"]
        self.assertEqual(self.mod.main(), 2)


if __name__ == "__main__":
    unittest.main()
