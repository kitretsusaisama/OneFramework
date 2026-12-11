"""Regression guards for the KF23 native/database qualification path."""
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / ".github/workflows/kf20-production-qualification.yml"
QUALIFICATION = ROOT / "scripts/kf23_qualification.sh"


class Kf23QualificationWorkflowTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.workflow = WORKFLOW.read_text(encoding="utf-8")
        cls.qualification = QUALIFICATION.read_text(encoding="utf-8")

    def test_rust_formatting_is_check_only(self):
        self.assertIn("cargo fmt --all -- --check", self.workflow)
        self.assertNotIn("cargo fmt --all\n", self.workflow)

    def test_ci_runs_all_kf23_python_source_regressions_with_pinned_pytest(self):
        self.assertIn("pytest==9.2.0", self.workflow)
        self.assertIn("python -m pytest -q scripts/tests/test_kf23*.py", self.workflow)

    def test_ci_compiles_and_executes_encrypted_artifact_server_core(self):
        self.assertIn(
            "cargo check --locked -p eghil-runtime-control --features encrypted-artifacts --all-targets",
            self.workflow,
        )
        self.assertIn(
            "cargo test --locked -p eghil-runtime-control --features encrypted-artifacts",
            self.workflow,
        )
        self.assertIn(
            "cargo clippy --locked -p eghil-runtime-control --features encrypted-artifacts --all-targets -- -D warnings",
            self.workflow,
        )

    def test_ci_runs_live_postgres_and_mysql_tests(self):
        self.assertIn("image: postgres:16-alpine", self.workflow)
        self.assertIn("image: mysql:8.0", self.workflow)
        self.assertIn(
            "cargo test --locked -p adapters --features kf23-key-agent-postgres --test kf20_fleet_trust_tests -- --ignored",
            self.workflow,
        )
        self.assertIn(
            "cargo test --locked -p adapters --features kf23-key-agent-mysql --test kf20_fleet_trust_tests -- --ignored",
            self.workflow,
        )

    def test_qualification_script_has_same_server_core_gates(self):
        self.assertIn(
            "cargo check --locked -p eghil-runtime-control --features encrypted-artifacts --all-targets",
            self.qualification,
        )
        self.assertIn(
            "cargo test --locked -p eghil-runtime-control --features encrypted-artifacts",
            self.qualification,
        )
        self.assertIn(
            "cargo clippy --locked -p eghil-runtime-control --features encrypted-artifacts --all-targets -- -D warnings",
            self.qualification,
        )

    def test_workflow_triggers_on_kf23_source_and_guard_changes(self):
        self.assertIn("- 'scripts/kf23*'", self.workflow)
        self.assertIn("- 'scripts/tests/test_kf23*'", self.workflow)


if __name__ == "__main__":
    unittest.main()
