from pathlib import Path
import importlib.util
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("kf03_lease_guard", ROOT / "scripts/kf03_lease_guard.py")
MODULE = importlib.util.module_from_spec(SPEC)
assert SPEC and SPEC.loader
sys.modules[SPEC.name] = MODULE
SPEC.loader.exec_module(MODULE)


class Kf03LeaseGuardTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.report = MODULE.audit(ROOT)
        cls.findings = {item["code"]: item for item in cls.report["findings"]}

    def test_phase_is_started_not_accepted(self):
        self.assertEqual(self.report["status"], "IN_PROGRESS")
        self.assertFalse(self.report["claims"]["kf03_accepted"])

    def test_persisted_model_and_bounded_lease_contract(self):
        for code in ("KF03-SRC-001", "KF03-SRC-002"):
            self.assertEqual(self.findings[code]["severity"], "PASS")

    def test_fail_closed_ports_and_in_memory_implementations(self):
        for code in ("KF03-SRC-003", "KF03-SRC-004", "KF03-SRC-005"):
            self.assertEqual(self.findings[code]["severity"], "PASS")

    def test_postgres_renewal_is_fenced_and_tenant_scoped(self):
        for code in ("KF03-SRC-006", "KF03-SRC-007"):
            self.assertEqual(self.findings[code]["severity"], "PASS")

    def test_mysql_renewal_is_fenced_and_tenant_scoped(self):
        for code in ("KF03-SRC-008", "KF03-SRC-009"):
            self.assertEqual(self.findings[code]["severity"], "PASS")

    def test_migrations_and_claim_state_transitions_are_present(self):
        for code in ("KF03-SRC-010", "KF03-SRC-011", "KF03-SRC-012"):
            self.assertEqual(self.findings[code]["severity"], "PASS")

    def test_broker_binding_excludes_mutable_expiry_but_live_fence_checks_it(self):
        self.assertEqual(self.findings["KF03-SRC-013"]["severity"], "PASS")
        self.assertTrue(self.report["claims"]["lease_aware_execution_authority_refresh_implemented"])

    def test_heartbeat_orchestration_and_relevant_regressions_are_authored(self):
        for code in ("KF03-SRC-014", "KF03-SRC-015", "KF03-SRC-016", "KF03-SRC-017", "KF03-SRC-020"):
            self.assertEqual(self.findings[code]["severity"], "PASS")
        self.assertTrue(self.report["claims"]["worker_heartbeat_implemented"])
        self.assertTrue(self.report["claims"]["heartbeat_lifecycle_tests_implemented"])

    def test_execution_authority_and_runtime_qualification_gaps_remain_visible(self):
        for code in (
            "KF03-SRC-018", "KF03-SRC-019", "KF03-SRC-021",
            "KF03-GAP-001", "KF03-GAP-002", "KF03-GAP-003", "KF03-GAP-004",
            "KF03-GAP-005", "KF03-GAP-006", "KF03-GAP-007", "KF03-VAL-001",
            "KF03-VAL-002", "KF03-OPS-001",
        ):
            self.assertEqual(self.findings[code]["severity"], "PASS" if "SRC" in code else "WARNING")
        self.assertTrue(self.report["claims"]["lease_aware_execution_authority_refresh_implemented"])
        self.assertTrue(self.report["claims"]["backend_commit_fence_present"])
        self.assertFalse(self.report["claims"]["postgres_in_transaction_revocation_lock_proven"])
        self.assertFalse(self.report["claims"]["mysql_in_transaction_revocation_lock_proven"])
        self.assertFalse(self.report["claims"]["rust_compiled"])
        self.assertFalse(self.report["claims"]["postgres_integration_run"])
        self.assertFalse(self.report["claims"]["mysql_integration_run"])


if __name__ == "__main__":
    unittest.main()
