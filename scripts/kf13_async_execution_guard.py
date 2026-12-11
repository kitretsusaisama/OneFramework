#!/usr/bin/env python3
"""KF13 durable async execution source-contract guard.

This is a source inspection guard. It does not compile Rust, execute SQL, or
qualify multi-process crash recovery. All runtime/infrastructure gates remain
separate evidence obligations.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(relative: str) -> str:
    return (ROOT / relative).read_text(encoding="utf-8")


def run_checks() -> dict:
    checks: list[dict] = []

    def add(name: str, passed: bool, evidence: str) -> None:
        checks.append({"name": name, "status": "PASS" if passed else "FAIL", "evidence": evidence})

    outbox = read("crates/platform-services/src/events/outbox.rs")
    pg_outbox = read("crates/adapters/src/database/postgres/outbox_storage.rs")
    mysql_outbox = read("crates/adapters/src/database/mysql/outbox_storage.rs")
    messaging_outbox = read("crates/adapters/src/messaging/outbox.rs")
    handoff = read("examples/eghil-host-worker/src/job_handoff.rs")
    job_intent = read("crates/adapters/src/job_intent.rs")
    host = read("examples/eghil-host-worker/src/main.rs")
    scheduler = read("platform/eghil-scheduler/src/lib.rs")
    notification_service = read("platform/eghil-notifications/src/lib.rs")
    notification_host = read("examples/eghil-host-demo/src/host.rs")
    notification_boot = read("examples/eghil-host-demo/src/lib.rs")
    pg_inbox = read("crates/adapters/src/database/postgres/inbox_storage.rs")
    mysql_inbox = read("crates/adapters/src/database/mysql/inbox_storage.rs")
    inbox_error = read("crates/platform-services/src/events/inbox.rs")
    migration_manifest = read("database/migrations-pairs/manifest.toml")
    job_state_tests = read("crates/adapters/tests/kf13_job_state_machine_tests.rs")
    pg_recovery = read("crates/adapters/src/database/postgres/workflow_storage/operator_recovery/commit.rs")
    mysql_recovery = read("crates/adapters/src/database/mysql/workflow_storage/operator_recovery/commit.rs")
    shared_recovery = read("crates/adapters/src/database/recovery_commit.rs")
    scheduler_pg = read("crates/adapters/src/database/postgres/scheduler_store.rs")
    scheduler_mysql = read("crates/adapters/src/database/mysql/scheduler_store.rs")
    scheduler_contract = read("platform/eghil-scheduler/src/durable.rs")
    version_checkpoint_tests = read("crates/adapters/tests/kf13_workflow_version_checkpoint_tests.rs")
    compensation_pg = read("crates/adapters/src/database/postgres/workflow_storage.rs")
    compensation_mysql = read("crates/adapters/src/database/mysql/workflow_storage.rs")

    add(
        "outbox_local_job_topic_has_exact_atomic_claim_contract",
        "LOCAL_JOB_ENQUEUE_TOPIC" in outbox
        and "fn claim_topic_batch(" in outbox
        and "claim_topic_batch requires an atomic topic predicate" in outbox
        and "fn claim_indeterminate_topic_batch(" in outbox
        and "claim_indeterminate_topic_batch requires an atomic topic predicate" in outbox,
        "Exact-topic and exact-topic-indeterminate claim APIs default to fail-closed when an adapter does not implement atomic topic filtering.",
    )
    add(
        "in_memory_claims_separate_broker_and_local_job_traffic",
        "record.topic != LOCAL_JOB_ENQUEUE_TOPIC" in outbox
        and "record.topic == topic" in outbox
        and "claim_indeterminate_topic_batch" in outbox,
        "In-memory generic delivery and reconciliation claims exclude the local job topic; exact-topic claims remain available to the handoff consumer.",
    )
    add(
        "legacy_messaging_memory_store_cannot_leak_local_jobs_to_generic_relays",
        "record.topic != LOCAL_JOB_ENQUEUE_TOPIC" in messaging_outbox
        and "fn claim_topic_batch(" in messaging_outbox
        and "fn claim_indeterminate_topic_batch(" in messaging_outbox
        and "record.topic == topic" in messaging_outbox,
        "The second in-memory OutboxStorage implementation also excludes local jobs from generic claims and supports exact-topic local consumption.",
    )
    add(
        "postgres_claims_filter_topics_inside_database_transactions",
        "o.topic <> 'eghil.jobs.enqueue'" in pg_outbox
        and "o.topic = $2" in pg_outbox
        and "o.delivery_status = 'indeterminate'" in pg_outbox
        and "FOR UPDATE OF o SKIP LOCKED" in pg_outbox
        and "lease_token = gen_random_uuid()" in pg_outbox,
        "PostgreSQL uses DB-clock eligibility, SKIP LOCKED, exact topic predicates, lease tokens and generic-topic exclusion.",
    )
    add(
        "mysql_claims_filter_topics_inside_database_transactions",
        "topic <> 'eghil.jobs.enqueue'" in mysql_outbox
        and "o.topic = ?" in mysql_outbox
        and "delivery_status = 'indeterminate'" in mysql_outbox
        and "FOR UPDATE SKIP LOCKED" in mysql_outbox
        and "lease_token = ?" in mysql_outbox,
        "MySQL uses DB-clock eligibility, SKIP LOCKED, exact topic predicates, lease tokens and generic-topic exclusion.",
    )
    add(
        "job_intent_envelope_is_versioned_and_idempotently_identified",
        'JOB_ENQUEUE_EVENT_TYPE: &str = "eghil.jobs.enqueue.v1"' in job_intent
        and 'JOB_ENQUEUE_SCHEMA: &str = "eghil.jobs.enqueue.v1"' in job_intent
        and 'format!("job-enqueue:{}", job.id)' in job_intent
        and '"job_id": job.id.to_string()' in job_intent
        and '"job": job_value' in job_intent,
        "Each intent carries an explicit schema, stable job UUID and idempotency key tied to that UUID.",
    )
    add(
        "job_intent_validation_checks_scope_state_and_envelope_shape",
        "object.len() != 3" in handoff
        and "record.event_type != JOB_ENQUEUE_EVENT_TYPE" in handoff
        and "record.topic != LOCAL_JOB_ENQUEUE_TOPIC" in handoff
        and "record.tenant_id != job_tenant" in handoff
        and "job.validate_enqueue_state().is_err()" in handoff,
        "Consumer rejects unknown envelope fields, wrong topic/type, tenant mismatch, malformed UUID and non-fresh job state.",
    )
    add(
        "enqueue_runs_off_async_executor_and_reconciles_uncertain_commit",
        "tokio::task::spawn_blocking" in handoff
        and "jobs_for_insert.enqueue(insert_job)" in handoff
        and "jobs.get(id)" in handoff
        and "same_job_identity(expected, &found)" in handoff,
        "Synchronous job store ports run on Tokio's blocking pool; read-back by stable UUID resolves duplicate and uncertain insert outcomes.",
    )
    add(
        "indeterminate_handoffs_are_reconciled_before_any_reinsert",
        "claim_indeterminate_topic_batch" in handoff
        and "ReconcileResult::Present" in handoff
        and "DeliveryStatus::Published" in handoff
        and "DeliveryStatus::Retrying" in handoff
        and "reconcile_indeterminate_fenced" in handoff
        and "Do not blindly repeat a side effect" in handoff,
        "Expired uncertain handoffs first inspect the authoritative job row; present resolves Published, missing resolves Retrying, conflict resolves DeadLetter, unknown remains Indeterminate.",
    )
    add(
        "handoff_uses_fenced_ack_retry_deadletter_and_indeterminate_transitions",
        "mark_published_fenced" in handoff
        and "schedule_retry_fenced" in handoff
        and "mark_dead_letter_fenced" in handoff
        and "mark_indeterminate_fenced" in handoff
        and "JOB_HANDOFF_MAX_ATTEMPTS" in handoff,
        "Every delivery state transition carries the exact outbox lease token; retries are bounded and backoff is capped.",
    )
    add(
        "host_wires_postgres_mysql_and_graceful_handoff_loop",
        "PgOutboxStorage::new" in host
        and "MySqlOutboxStorage::new" in host
        and "JobOutboxHandoffPump::new" in host
        and "handoff.run_once(job_handoff::system_epoch_ms())" in host
        and "job_handoff_handle" in host
        and 'job outbox handoff shutdown deadline exceeded' in host,
        "Host selects the active driver, starts the durable local-topic consumer, supports one-shot operation and joins the worker loop during shutdown.",
    )
    add(
        "scheduler_task_shutdown_is_cooperative_and_joined",
        "tokio::sync::watch::channel(false)" in host
        and "scheduler_shutdown_tx.send(true)" in host
        and "scheduler_shutdown.changed()" in host
        and "timeout(std::time::Duration::from_secs(35), &mut scheduler_handle)" in host
        and "scheduler_handle.abort();" in host,
        "The scheduler exits on an explicit shutdown signal, joins under a bounded deadline, and only aborts as a logged deadline fallback; a timed-out publication can still have an uncertain external outcome.",
    )
    add(
        "host_publishes_durable_job_intent_service_to_application_modules",
        'r.insert("jobs.intent_publisher", job_intents.clone())?' in host
        and "JobIntentPublisher::new(" in host
        and "job_intent_outbox.clone()" in host
        and "JobOutboxHandoffPump::new(" in host,
        "The database-backed host registers a job-intent producer service and starts the matching exact-topic consumer from the same selected outbox adapter.",
    )
    add(
        "handoff_lease_is_bounded_and_single_record",
        "JOB_HANDOFF_LEASE_MS: u64 = 300_000" in handoff
        and "JOB_HANDOFF_MAX_ATTEMPTS: u32 = 12" in handoff
        and "claim_topic_batch(" in handoff
        and "claim_indeterminate_topic_batch(" in handoff
        and "Do not blindly repeat a side effect" in handoff,
        "One intent is processed per pass under a bounded lease and attempt budget; expired uncertain effects are read-back reconciled before reinsertion.",
    )
    add(
        "scheduler_uses_async_job_intent_publisher_not_direct_job_store_enqueue",
        "scheduler.tick_async(now" in host
        and "job_intents.enqueue(&job" in host
        and "jobs.enqueue(job)?;" not in host
        and "pub async fn tick_async" in scheduler,
        "Scheduler tick now awaits canonical job-intent publication; its in-memory definitions/last-fired state and non-durable occurrence semantics remain open.",
    )
    add(
        "notification_business_producer_uses_canonical_job_intent_publisher",
        "pub async fn dispatch_notification" in notification_service
        and "port.enqueue(" in notification_service
        and ").await" in notification_service
        and "ctx.origin,\n                ).await?;" in notification_service
        and "job.tenant_id = delivery.tenant_id;" in notification_host
        and "self.publisher" in notification_host
        and "self.store.enqueue(job)" not in notification_host
        and "JobIntentPublisher::new(Arc::new(outbox))" in notification_boot,
        "Both queued notification paths await publication; the producer preserves tenant scope and correlation/causation metadata in the canonical local job-intent envelope.",
    )
    add(
        "ordered_inbox_cursor_is_transactional_and_driver_symmetric",
        "execute_once_ordered" in pg_inbox
        and "execute_once_ordered" in mysql_inbox
        and "FOR UPDATE" in pg_inbox
        and "FOR UPDATE" in mysql_inbox
        and "platform_inbox_aggregate_cursors" in pg_inbox
        and "platform_inbox_aggregate_cursors" in mysql_inbox
        and "ordered_identity_digest" in pg_inbox
        and "ordered_identity_digest" in mysql_inbox
        and "SequenceViolation" in inbox_error
        and "20261124000001_kf13_ordered_inbox" in migration_manifest
        and "postgres_ordered_inbox_rejects_gaps_and_advances_only_committed_sequences" in read("crates/adapters/tests/kf04_durable_inbox_tests.rs")
        and "mysql_ordered_inbox_rejects_gaps_and_advances_only_committed_sequences" in read("crates/adapters/tests/kf04_durable_inbox_tests.rs")
        and read("crates/adapters/tests/kf04_durable_inbox_tests.rs").count("let changed_identity =") == 2,
        "Both drivers lock/update the per-consumer aggregate cursor in the inbox transaction; event digest also binds aggregate identity and sequence, while gaps/stale deliveries fail closed.",
    )
    add(
        "job_state_machine_database_regressions_cover_both_drivers",
        "postgres_claim_state_machine_reclaims_with_new_fence_and_dead_letters_exhaustion" in job_state_tests
        and "mysql_claim_state_machine_reclaims_with_new_fence_and_dead_letters_exhaustion" in job_state_tests
        and "renew_claim" in job_state_tests
        and "complete_claim" in job_state_tests
        and "claim_generation" in job_state_tests
        and "lease_expires_at" in job_state_tests
        and "EGHIL_TEST_POSTGRES_PLATFORM_URL" in job_state_tests
        and "EGHIL_TEST_MYSQL_PLATFORM_URL" in job_state_tests,
        "Environment-gated PostgreSQL/MySQL runtime tests are authored for claim, heartbeat, lease expiry/reclaim, generation fencing, attempt exhaustion, deadline expiry and terminal success/dead-letter transitions; native execution is NOT_RUN.",
    )
    add(
        "recovery_commit_store_is_implemented_symmetrically_and_fenced",
        "impl WorkflowRecoveryOperationCommitStore for PgWorkflowStorage" in pg_recovery
        and "impl WorkflowRecoveryOperationCommitStore for MySqlWorkflowStorage" in mysql_recovery
        and "check_and_advance_resource_fence" in pg_recovery
        and "check_and_advance_resource_fence" in mysql_recovery
        and "platform_outbox" in pg_recovery
        and "platform_outbox" in mysql_recovery
        and "append_audit" in pg_recovery
        and "append_audit" in mysql_recovery
        and "command_digest" in shared_recovery
        and "prepare_mutation" in shared_recovery
        and "20261124000002_kf13_recovery_commit_receipts" in migration_manifest,
        "PostgreSQL/MySQL recovery adapters commit projection/attempt/checkpoint, event, KF04 outbox, hash-chained audit, terminal execution and idempotent receipt under both fencing authorities in one transaction; live database qualification remains NOT_RUN.",
    )
    add(
        "persistent_scheduler_is_driver_symmetric_and_host_selected",
        "impl DurableScheduleStore for PgScheduleStore" in scheduler_pg
        and "impl DurableScheduleStore for MySqlScheduleStore" in scheduler_mysql
        and "FOR UPDATE SKIP LOCKED" in scheduler_pg
        and "FOR UPDATE SKIP LOCKED" in scheduler_mysql
        and "fence_epoch" in scheduler_pg and "fence_epoch" in scheduler_mysql
        and "mark_published" in scheduler_pg and "mark_published" in scheduler_mysql
        and "platform_scheduler_occurrences" in scheduler_pg and "platform_scheduler_occurrences" in scheduler_mysql
        and "PgScheduleStore::new" in host and "MySqlScheduleStore::new" in host
        and "store.claim_due(&worker_id, 64, 120_000)" in host
        and "store.mark_published(&claim)" in host
        and "materialize_due" in scheduler_contract
        and "CatchUp" in scheduler_contract and "FireOnce" in scheduler_contract and "Skip" in scheduler_contract,
        "Both SQL drivers persist definition revisions and uniquely keyed occurrences, claim with DB time/lease token/fence epoch, apply explicit bounded misfire policies and publish through the canonical job-intent outbox.",
    )
    add(
        "schedule_catalog_supports_thread_safe_runtime_registration_and_durable_reconciliation",
        "state: RwLock<ScheduleRegistryState>" in scheduler
        and "pub fn register(&self, item: ScheduleItem)" in scheduler
        and "pub fn replace(&self, item: ScheduleItem)" in scheduler
        and "pub fn register_hooks_scoped" in scheduler
        and "hooks_for_item(&item)" in scheduler
        and "schedule_hooks_are_scope_bound_when_tenants_share_a_name" in scheduler
        and "shared_registry_accepts_runtime_registration_and_immutable_revision_replacement" in scheduler
        and 'r.insert("jobs.schedule_registry", self.schedule_registry.clone())?' in host
        and "for item in scheduler.registry().items()" in host
        and "store.register(item.clone()).await" in host,
        "The Arc-shared schedule catalog accepts live module registration/replacement, binds hooks to scope-qualified keys to prevent cross-tenant callback bleed, and reconciles the current immutable definition snapshot before claiming occurrences.",
    )
    add(
        "version_pin_and_checkpoint_restart_tests_are_authored_for_both_drivers",
        "postgres_pins_workflow_definition_and_restores_checkpoint_after_adapter_reopen" in version_checkpoint_tests
        and "mysql_pins_workflow_definition_and_restores_checkpoint_after_adapter_reopen" in version_checkpoint_tests
        and "first.get(&v1_registration.reference)" in version_checkpoint_tests
        and "reopened.list_for_instance" in version_checkpoint_tests
        and "WorkflowState::Validating" in version_checkpoint_tests,
        "Environment-gated restart tests cover immutable definition versions, legal lifecycle transitions, durable attempts and checkpoints after adapter reconstruction; execution requires both live database drivers.",
    )
    add(
        "saga_recovery_is_discoverable_and_host_supervised",
        "impl WorkflowCompensationWorkDiscovery for PgWorkflowStorage" in compensation_pg
        and "impl WorkflowCompensationWorkDiscovery for MySqlWorkflowStorage" in compensation_mysql
        and "workflow-saga-compensation" in host
        and "WorkflowCompensationRunner::new" in host
        and "list_compensating_work(64)" in host
        and "run_next(scope, instance_id)" in host,
        "Both drivers discover exact scope-qualified compensating instances; worker host runs the existing reverse-ordinal ledger runner only through the registered immutable handler registry.",
    )
    add(
        "worker_critical_loops_have_restart_supervisor_and_bounded_drain",
        "fn spawn_supervised" in host
        and "critical worker task panicked; restarting" in host
        and "workflow-dispatcher" in host
        and "workflow-saga-compensation" in host
        and "supervised_worker_restarts_after_panic_and_stops_cleanly" in host,
        "Scheduler, outbox, handoff, workflow wake-up, dispatcher and saga loops restart after panic/early return with capped backoff and cooperative shutdown; supervisor unit test is authored but Rust execution is NOT_RUN.",
    )

    add(
        "scheduler_rejects_unregistered_operation_instead_of_synthesizing_policy",
        "scheduled operation has no registered job definition" in host
        and "unwrap_or_else(|| {\n                        let mut def = JobDef::new" not in host,
        "Unknown schedule operation is fail-closed; no synthetic one-attempt job policy is generated.",
    )
    add(
        "rust_regressions_cover_handoff_replay_poison_and_topic_ownership",
        handoff.count("#[tokio::test]") >= 5
        and "local_intent_is_inserted_before_outbox_ack" in handoff
        and "duplicate_job_id_is_reconciled_without_a_second_insert" in handoff
        and "expired_indeterminate_handoff_reconciles_without_blind_reenqueue" in handoff
        and "generic_delivery_and_reconciliation_claims_exclude_local_job_topic" in handoff
        and "malformed_job_intent_is_dead_lettered_without_echoing_payload" in handoff,
        "Five Rust async regression tests are authored; they are not marked as executed in this environment.",
    )

    add(
        "adapter_messaging_memory_store_has_topic_isolation_regressions",
        messaging_outbox.count("#[tokio::test]") >= 2
        and "generic_relay_claims_exclude_local_job_topic" in messaging_outbox
        and "exact_topic_claims_and_reconciles_local_job_intents" in messaging_outbox,
        "Two Rust tests are authored for the second in-memory OutboxStorage implementation; native execution remains NOT_RUN.",
    )

    passed = sum(check["status"] == "PASS" for check in checks)
    return {
        "phase": "KF13",
        "guard": "kf13_async_execution_guard",
        "evidence_class": "SOURCE_STATIC_ONLY",
        "status": "PASS" if passed == len(checks) else "FAIL",
        "passed": passed,
        "failed": len(checks) - passed,
        "total": len(checks),
        "native_rust": "NOT_RUN_TOOLCHAIN_UNAVAILABLE",
        "database_integration": "NOT_RUN",
        "multi_process_crash_recovery": "NOT_RUN",
        "known_gaps": [
            "PostgreSQL/MySQL runtime qualification for recovery commits, scheduler persistence, ordered inbox and job/workflow/saga state machines is NOT_RUN; the source guard does not prove transactional behavior under live concurrent processes.",
            "The outbox-to-job handoff remains at-least-once across two stores and depends on stable job UUID read-back reconciliation; it is not a cross-store atomic transaction.",
            "The scheduler has an explicit degraded in-memory no-database mode. Persistent mode reconciles live catalog snapshots before claim; application modules must obtain jobs.schedule_registry and register/replace validated definitions through it.",
            "The host exposes the compensation handler registry to application modules, but the application must bind operation-specific compensation handlers before the saga worker can execute work.",
            "The host registers workflow recovery storage ports but does not invent production authorization, worker authentication, evidence verification, provider replay or active-operation heartbeat/cancellation adapters; the application must compose the recovery executor.",
            "The process-trace API intentionally reports NOT_RUN until a qualified OS-level ETW/eBPF observer is installed; no zero-build guarantee is claimed.",
            "`crates/build` is restored, but cargo, rustc and rustfmt are unavailable, so native compilation/tests/formatting/Clippy/doc tests cannot be run.",
            "KF10 and KF11 predecessor acceptance remains unresolved.",
            "Multi-process kill/restart/partition chaos tests, throughput/load/SLO measurements and production security review remain open.",
        ],
        "checks": checks,
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    report = run_checks()
    rendered = json.dumps(report, indent=2, sort_keys=True)
    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(rendered + "\n", encoding="utf-8")
    print(rendered)
    return 0 if report["status"] == "PASS" else 1


if __name__ == "__main__":
    raise SystemExit(main())
