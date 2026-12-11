"""Source-contract regression for the KF13 local durable job handoff."""
from pathlib import Path
import importlib.util
import unittest

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "kf13_async_execution_guard",
    ROOT / "scripts/kf13_async_execution_guard.py",
)
GUARD = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(GUARD)


class Kf13AsyncExecutionGuardTests(unittest.TestCase):
    def test_kf13_source_contracts_pass(self):
        report = GUARD.run_checks()
        self.assertEqual(report["status"], "PASS", report)
        self.assertEqual(report["passed"], report["total"])
        self.assertEqual(report["native_rust"], "NOT_RUN_TOOLCHAIN_UNAVAILABLE")
        self.assertEqual(report["database_integration"], "NOT_RUN")

    def test_local_job_handoff_is_not_a_broker_publish_path(self):
        outbox = (ROOT / "crates/platform-services/src/events/outbox.rs").read_text()
        self.assertIn("record.topic != LOCAL_JOB_ENQUEUE_TOPIC", outbox)
        self.assertIn("fn claim_topic_batch(", outbox)
        self.assertIn("fn claim_indeterminate_topic_batch(", outbox)

    def test_all_in_memory_outbox_adapters_keep_local_topic_private(self):
        messaging = (ROOT / "crates/adapters/src/messaging/outbox.rs").read_text()
        self.assertIn("record.topic != LOCAL_JOB_ENQUEUE_TOPIC", messaging)
        self.assertIn("generic_relay_claims_exclude_local_job_topic", messaging)
        self.assertIn("exact_topic_claims_and_reconciles_local_job_intents", messaging)

    def test_application_modules_receive_job_intent_publisher(self):
        host = (ROOT / "examples/eghil-host-worker/src/main.rs").read_text()
        self.assertIn('r.insert("jobs.intent_publisher", job_intents.clone())?', host)
        self.assertIn("JobIntentPublisher::new(", host)
        self.assertIn("job_intent_outbox.clone()", host)

    def test_scheduler_and_notification_producer_use_job_intents(self):
        worker = (ROOT / "examples/eghil-host-worker/src/main.rs").read_text()
        demo_host = (ROOT / "examples/eghil-host-demo/src/host.rs").read_text()
        self.assertIn("scheduler.tick_async(now", worker)
        self.assertNotIn("jobs.enqueue(job)?;", worker)
        self.assertIn("self.publisher", demo_host)
        self.assertIn("job.tenant_id = delivery.tenant_id;", demo_host)
        self.assertNotIn("self.store.enqueue(job)", demo_host)
        notify = (ROOT / "platform/eghil-notifications/src/lib.rs").read_text()
        self.assertIn("ctx.origin,\n                ).await?;", notify)

    def test_database_job_state_machine_regressions_are_authored(self):
        tests = (ROOT / "crates/adapters/tests/kf13_job_state_machine_tests.rs").read_text()
        self.assertIn("postgres_claim_state_machine_reclaims_with_new_fence", tests)
        self.assertIn("mysql_claim_state_machine_reclaims_with_new_fence", tests)
        self.assertIn("renew_claim", tests)
        self.assertIn("claim_generation", tests)

    def test_scheduler_has_cooperative_bounded_shutdown(self):
        host = (ROOT / "examples/eghil-host-worker/src/main.rs").read_text()
        self.assertIn("tokio::sync::watch::channel(false)", host)
        self.assertIn("scheduler_shutdown.changed()", host)
        self.assertIn("scheduler_shutdown_tx.send(true)", host)
        self.assertIn("timeout(std::time::Duration::from_secs(35), &mut scheduler_handle)", host)

    def test_ordered_inbox_is_implemented_for_both_database_dialects(self):
        pg = (ROOT / "crates/adapters/src/database/postgres/inbox_storage.rs").read_text()
        mysql = (ROOT / "crates/adapters/src/database/mysql/inbox_storage.rs").read_text()
        self.assertIn("execute_once_ordered", pg)
        self.assertIn("execute_once_ordered", mysql)
        self.assertIn("platform_inbox_aggregate_cursors", pg)
        self.assertIn("platform_inbox_aggregate_cursors", mysql)
        self.assertIn("ordered_identity_digest", pg)
        self.assertIn("ordered_identity_digest", mysql)

    def test_guard_reports_runtime_acceptance_gaps_not_missing_source_implementations(self):
        report = GUARD.run_checks()
        gaps = "\n".join(report["known_gaps"])
        self.assertIn("runtime qualification", gaps)
        self.assertIn("at-least-once", gaps)
        self.assertIn("ETW/eBPF observer", gaps)
        self.assertNotIn("WorkflowRecoveryOperationCommitStore adapters remain absent", gaps)

    def test_kf13_01_to_07_source_boundaries_exist(self):
        report = GUARD.run_checks()
        names = {row["name"] for row in report["checks"]}
        self.assertTrue({
            "recovery_commit_store_is_implemented_symmetrically_and_fenced",
            "persistent_scheduler_is_driver_symmetric_and_host_selected",
            "version_pin_and_checkpoint_restart_tests_are_authored_for_both_drivers",
            "saga_recovery_is_discoverable_and_host_supervised",
            "worker_critical_loops_have_restart_supervisor_and_bounded_drain",
        }.issubset(names))

    def test_host_uses_the_same_selected_database_driver(self):
        host = (ROOT / "examples/eghil-host-worker/src/main.rs").read_text()
        self.assertIn("DbPool::Postgres(pool) =>", host)
        self.assertIn("PgOutboxStorage::new", host)
        self.assertIn("DbPool::MySql(pool) =>", host)
        self.assertIn("MySqlOutboxStorage::new", host)


if __name__ == "__main__":
    unittest.main()
