"""Unit tests for scripts/template_audit.py (ADR-P0-06).

The real templates must pass; a synthetic template that names an internal crate
or declares a second dependency must fail.
"""
import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE.parent / "template_audit.py"


def load_module():
    spec = importlib.util.spec_from_file_location("template_audit", SCRIPT)
    mod = importlib.util.module_from_spec(spec)
    sys.modules["template_audit"] = mod
    spec.loader.exec_module(mod)
    return mod


class TemplateAuditTests(unittest.TestCase):
    def setUp(self):
        self.mod = load_module()

    def test_both_real_templates_pass(self):
        # The shipped templates are the product's consumer surface.
        self.assertEqual(self.mod.main(), 0)

    def test_internal_crate_import_is_a_violation(self):
        with tempfile.TemporaryDirectory() as d:
            tpl = Path(d) / "bad"
            (tpl / "src").mkdir(parents=True)
            (tpl / "Cargo.toml").write_text(
                '[package]\nname="__PROJECT_CRATE__"\n[dependencies]\n__KELSON_DEPENDENCY__\n'
            )
            (tpl / "src" / "lib.rs").write_text("use keel_http::healthz;\n")
            problems = self.mod.audit_template(tpl)
            self.assertTrue(any("internal crate `keel_http::`" in p for p in problems), problems)

    def test_second_dependency_is_a_violation(self):
        with tempfile.TemporaryDirectory() as d:
            tpl = Path(d) / "bad"
            (tpl / "src").mkdir(parents=True)
            (tpl / "Cargo.toml").write_text(
                '[package]\nname="__PROJECT_CRATE__"\n'
                '[dependencies]\n__KELSON_DEPENDENCY__\nserde = "1"\n'
            )
            problems = self.mod.audit_template(tpl)
            self.assertTrue(any("exactly one dependency" in p for p in problems), problems)


if __name__ == "__main__":
    unittest.main()
