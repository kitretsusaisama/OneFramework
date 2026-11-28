from pathlib import Path
import importlib.util
import unittest
import sys

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("kf02_contract_guard", ROOT / "scripts/kf02_contract_guard.py")
MODULE = importlib.util.module_from_spec(SPEC)
assert SPEC and SPEC.loader
sys.modules[SPEC.name] = MODULE
SPEC.loader.exec_module(MODULE)


class Kf02ContractGuardTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.report = MODULE.audit(ROOT)
        cls.findings = {item["code"]: item for item in cls.report["findings"]}

    def test_kernel_public_error_projection_exists(self):
        self.assertEqual(self.findings["KF02-SRC-001"]["severity"], "PASS")

    def test_kernel_error_serialization_is_redacted(self):
        self.assertEqual(self.findings["KF02-SRC-002"]["severity"], "PASS")

    def test_untrusted_wire_message_is_not_approved_on_deserialization(self):
        self.assertEqual(self.findings["KF02-SRC-015"]["severity"], "PASS")

    def test_http_uses_public_projection(self):
        self.assertEqual(self.findings["KF02-SRC-004"]["severity"], "PASS")

    def test_foundation_classifications_are_kernel_reexports(self):
        self.assertEqual(self.findings["KF02-SRC-005"]["severity"], "PASS")

    def test_legacy_error_is_explicit_bridge(self):
        self.assertEqual(self.findings["KF02-SRC-006"]["severity"], "PASS")

    def test_common_ids_and_operation_id_have_one_source(self):
        self.assertEqual(self.findings["KF02-SRC-008"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-009"]["severity"], "PASS")

    def test_no_duplicate_canonical_type_definitions(self):
        self.assertEqual(self.findings["KF02-SRC-016"]["severity"], "PASS")

    def test_runtime_local_context_has_distinct_name(self):
        self.assertEqual(self.findings["KF02-SRC-010"]["severity"], "PASS")

    def test_deadline_and_testkit_clock_are_deterministic(self):
        self.assertEqual(self.findings["KF02-SRC-011"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-012"]["severity"], "PASS")

    def test_region_static_constructor_cannot_return_empty_value(self):
        self.assertEqual(self.findings["KF02-SRC-013"]["severity"], "PASS")

    def test_active_execution_context_is_not_deserializable(self):
        self.assertEqual(self.findings["KF02-SRC-017"]["severity"], "PASS")

    def test_wasm_snapshot_is_downgraded_and_all_host_backends_reject_it(self):
        self.assertEqual(self.findings["KF02-SRC-018"]["severity"], "PASS")

    def test_error_code_registry_matches_kernel_constants(self):
        self.assertEqual(self.findings["KF02-SRC-014"]["severity"], "PASS")

    def test_signed_context_protocol_and_execution_enforcement(self):
        self.assertEqual(self.findings["KF02-SRC-019"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-020"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-021"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-022"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-023"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-024"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-025"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-026"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-027"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-028"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-029"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SEC-001"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SEC-002"]["severity"], "WARNING")
        self.assertEqual(self.findings["KF02-SEC-003"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SEC-004"]["severity"], "WARNING")

    def test_job_payload_attempt_and_worker_claim_are_signed(self):
        self.assertTrue(self.report["claims"]["job_full_snapshot_binding_present"])
        self.assertTrue(self.report["claims"]["job_payload_attempt_worker_claim_metadata_bound"])
        self.assertTrue(self.report["claims"]["job_lease_fencing_token_bound"])
        self.assertEqual(self.findings["KF02-SRC-031"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-032"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-033"]["severity"], "PASS")
        self.assertTrue(self.report["claims"]["job_deadline_enforced_during_claim_and_mutation"])
        self.assertEqual(self.findings["KF02-SRC-034"]["severity"], "PASS")
        self.assertTrue(self.report["claims"]["legacy_unfenced_mutations_fail_closed"])
        self.assertEqual(self.findings["KF02-SEC-005"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-035"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-036"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-037"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-SRC-038"]["severity"], "PASS")

    def test_job_signing_is_exclusive_to_claim_broker(self):
        self.assertEqual(self.findings["KF02-SRC-038"]["severity"], "PASS")

    def test_job_context_deadline_remains_bounded_while_attestation_refreshes(self):
        self.assertTrue(self.report["claims"]["job_context_deadline_cannot_exceed_job_or_profile"])
        self.assertEqual(self.findings["KF02-SRC-030"]["severity"], "PASS")

    def test_postgres_replay_store_is_atomic_and_platform_scoped(self):
        self.assertTrue(self.report["claims"]["postgres_cluster_wide_replay_adapter_present"])
        self.assertTrue(self.report["claims"]["async_replay_port_requires_cluster_wide_store"])

    def test_restored_build_crate_is_detected_without_claiming_compilation(self):
        self.assertEqual(self.findings["KF02-BLD-001"]["severity"], "PASS")
        self.assertTrue((ROOT / "crates/build/Cargo.toml").is_file())
        self.assertFalse(self.report["claims"]["rust_compiled"])

    def test_legacy_error_serialization_is_public_projection_only(self):
        self.assertEqual(self.findings["KF02-ERR-001"]["severity"], "PASS")
        self.assertEqual(self.findings["KF02-ERR-003"]["severity"], "WARNING")

    def test_report_never_claims_rust_compilation(self):
        self.assertFalse(self.report["claims"]["rust_compiled"])
        self.assertFalse(self.report["claims"]["cargo_tests_run"])


if __name__ == "__main__":
    unittest.main()
