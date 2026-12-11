import importlib.util
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("kf04_outbox_guard", ROOT / "scripts/kf04_outbox_guard.py")
MODULE = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(MODULE)


class Kf04OutboxGuardTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.report = MODULE.inspect(ROOT)

    def test_all_kf04_source_contracts_pass(self):
        failed = [row for row in self.report["checks"] if row["status"] != "PASS"]
        self.assertEqual(failed, [])

    def test_expiry_is_exclusive(self):
        core = (ROOT / "crates/platform-services/src/events/outbox.rs").read_text()
        self.assertIn("expiry <= now_epoch_ms", core)

    def test_indeterminate_is_not_delivery_claimable(self):
        core = (ROOT / "crates/platform-services/src/events/outbox.rs").read_text()
        self.assertIn("DeliveryStatus::Indeterminate | DeliveryStatus::Published | DeliveryStatus::DeadLetter => false", core)

    def test_capability_defaults_fail_closed(self):
        core = (ROOT / "crates/platform-services/src/events/outbox.rs").read_text()
        self.assertGreaterEqual(core.count("OutboxStorageError::UnsupportedOperation"), 3)

    def test_database_gap_is_explicit(self):
        self.assertTrue(any("separate legacy eghil_event" in item for item in self.report["limitations"]))

    def test_publisher_default_is_conservative(self):
        publisher = (ROOT / "crates/platform-services/src/events/publisher.rs").read_text()
        self.assertIn("kind: PublishFailureKind::UnknownOutcome", publisher)

    def test_worker_does_not_classify_error_text(self):
        worker = (ROOT / "crates/platform-services/src/events/worker.rs").read_text()
        self.assertIn("publish_with_outcome(envelope)", worker)
        self.assertNotIn("FailureClassifier::classify", worker)


if __name__ == "__main__":
    unittest.main()
