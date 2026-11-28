#!/usr/bin/env python3
"""Source-level KF-04 outbox correctness guard. Does not replace Rust/DB tests."""
from __future__ import annotations
import argparse
import json
from pathlib import Path


def inspect(root: Path) -> dict:
    core = (root / "crates/platform-services/src/events/outbox.rs").read_text()
    adapter = (root / "crates/adapters/src/messaging/outbox.rs").read_text()
    reconciler = (root / "crates/platform-services/src/reconciliation/reconciler.rs").read_text()
    worker = (root / "crates/platform-services/src/events/worker.rs").read_text()
    tests = (root / "crates/platform-services/tests/kf04_outbox_invariants_tests.rs").read_text()
    adapter_tests = (root / "crates/adapters/tests/outbox_inbox_tests.rs").read_text()

    checks = []
    def check(code: str, condition: bool, detail: str) -> None:
        checks.append({"id": code, "status": "PASS" if condition else "FAIL", "detail": detail})

    check("KF04-SRC-001", "UnsupportedOperation" in core and "enqueue_batch_atomic" in core,
          "Storage capability fallback is explicit and fail-closed")
    trait_port = core[core.index("pub trait OutboxStorage"):core.index("/// Validates the complete live-lease fence")]
    check("KF04-SRC-002", "fn mark_indeterminate_fenced" in trait_port and "fn reconcile_indeterminate_fenced" in trait_port
          and "fn mark_indeterminate_fenced" in trait_port and "UnsupportedOperation" not in trait_port[trait_port.index("fn mark_indeterminate_fenced"):],
          "Indeterminate transitions are mandatory storage-port capabilities")
    check("KF04-SRC-003", "fn validate_live_lease" in core and "expiry <= now_epoch_ms" in core,
          "Platform store uses exclusive expiry boundary")
    check("KF04-SRC-004", "validate_live_lease(record, worker_id, lease_token, now_epoch_ms)" in core,
          "Terminal transitions share complete owner/token/status/expiry fence")
    check("KF04-SRC-005", "fn mark_dead_letter_fenced" in core and "now_epoch_ms: u64" in core,
          "Dead-letter operation carries an explicit observation time")
    check("KF04-SRC-006", "eligible.sort_by_key" in core and "stream_predecessor_blocks" in core,
          "Platform claims are deterministic and preserve aggregate sequence")
    check("KF04-SRC-007", "fn enqueue_batch_atomic_sync" in core and "batch_keys" in core and "batch_ids" in core,
          "Platform batch validates all IDs/keys before inserting any row")
    check("KF04-SRC-008", "enqueue_batch_atomic(outbox_records).await" in core and "Arc<dyn OutboxStorage>" in core,
          "Atomic domain coordinator uses storage port batch transaction")
    check("KF04-SRC-009", "claim_indeterminate_batch" in core and "DeliveryStatus::Indeterminate" in core,
          "Expired indeterminate rows have a distinct reconciliation-claim path")
    check("KF04-SRC-010", "fn validate_active_lease" in adapter and "expiry <= now_epoch_ms" in adapter,
          "Adapter uses the same exclusive expiry boundary")
    check("KF04-SRC-011", "eligible.sort_by_key" in adapter and "stream_blocked" in adapter,
          "Adapter claim order is deterministic and aggregate-sequenced")
    check("KF04-SRC-012", "fn enqueue_batch_atomic_sync" in adapter and "ids_seen" in adapter,
          "Adapter batch enqueue validates all keys and record IDs")
    check("KF04-SRC-013", "claim_indeterminate_batch" in adapter,
          "Adapter supports separate indeterminate reconciliation leases")
    check("KF04-SRC-014", "Arc<dyn OutboxStorage>" in reconciler and "claim_indeterminate_batch" in reconciler,
          "Reconciler depends on storage abstraction, not a concrete in-memory store")
    check("KF04-SRC-015", "mark_dead_letter_fenced" in worker and "now_epoch_ms" in worker,
          "Relay worker supplies time for fenced dead-letter transition")
    check("KF04-SRC-016", "PublishFailureKind::UnknownOutcome" in worker and "mark_indeterminate_fenced" in worker,
          "Typed ambiguous publish outcomes transition to Indeterminate, not retry")
    check("KF04-SRC-017", "UnknownOutcome => false" in (root / "crates/platform-services/src/events/retry.rs").read_text(),
          "Retry policy itself rejects blind retry of unknown delivery outcomes")
    check("KF04-SRC-018", "does not provide crash-atomicity" in core,
          "In-memory domain coordinator is not misrepresented as durable transaction")
    publisher = (root / "crates/platform-services/src/events/publisher.rs").read_text()
    check("KF04-SRC-019", "enum PublishFailureKind" in publisher and "UnknownOutcome" in publisher,
          "Publisher exposes typed delivery-certainty outcomes")
    check("KF04-SRC-020", "kind: PublishFailureKind::UnknownOutcome" in publisher,
          "Legacy publishers default to conservative unknown delivery certainty")
    check("KF04-SRC-021", "validate_new_record" in core and "clean Pending state" in core,
          "Platform enqueue rejects caller-preseeded mutable dispatch state")
    check("KF04-SRC-022", "duplicate aggregate event_sequence" in core and "duplicate aggregate event_sequence" in adapter,
          "Platform and adapter stores reject duplicate aggregate sequence values")
    check("KF04-SRC-023", "publish_with_outcome(envelope)" in worker and "FailureClassifier::classify" not in worker,
          "Worker makes retry safety decisions from typed outcomes rather than error text")
    check("KF04-TEST-001", "expired_lease_cannot_finalize_before_another_worker_reclaims_it" in tests,
          "Exact lease-expiry stale-finalization regression test is present")
    check("KF04-TEST-002", "atomic_domain_batch_does_not_leak_prefix" in tests,
          "Batch insertion partial-prefix regression test is present")
    check("KF04-TEST-003", "aggregate_stream_claims_only_the_oldest" in tests,
          "Aggregate stream-order regression test is present")
    check("KF04-TEST-004", "expired_indeterminate_record_can_be_reclaimed" in tests,
          "Expired indeterminate reconciliation lease test is present")
    check("KF04-TEST-005", "test_adapter_fences_retry_and_deadletter_at_exact_lease_expiry" in adapter_tests,
          "Adapter exact-expiry retry/dead-letter tests are present")
    check("KF04-TEST-006", "test_duplicate_record_id_does_not_overwrite_existing_outbox_record" in adapter_tests,
          "Adapter duplicate UUID overwrite regression test is present")
    check("KF04-TEST-007", "test_relay_worker_moves_ambiguous_publish_to_indeterminate" in (root / "crates/platform-services/tests/durable_outbox_tests.rs").read_text(),
          "Relay worker timeout outcome regression test is present")
    check("KF04-TEST-008", "test_adapter_reclaims_expired_indeterminate_with_reconciliation_fence" in adapter_tests,
          "Adapter indeterminate reclaim regression test is present")
    check("KF04-TEST-009", "enqueue_rejects_caller_preseeded_lease_state" in tests,
          "Platform store rejects forged enqueue-time lease state")
    check("KF04-TEST-010", "enqueue_batch_rejects_duplicate_aggregate_sequence_atomically" in tests,
          "Platform atomic batch rejects duplicate aggregate sequence values")
    check("KF04-TEST-011", "test_adapter_rejects_preseeded_lease_state_and_duplicate_aggregate_sequence" in adapter_tests,
          "Adapter rejects forged enqueue-time lease state and duplicate stream positions")
    worker_tests = (root / "crates/platform-services/tests/durable_outbox_tests.rs").read_text()
    check("KF04-TEST-012", "test_typed_publish_failure_overrides_ambiguous_error_text_when_not_accepted" in worker_tests
          and "test_typed_publish_unknown_outcome_ignores_permanent_looking_error_text" in worker_tests
          and "test_typed_permanent_not_accepted_deadletters_even_if_error_says_timeout" in worker_tests
          and "test_typed_rate_limit_honors_retry_after_without_text_parsing" in worker_tests,
          "Typed publisher outcomes dominate misleading error-message keywords")

    pg = (root / "crates/adapters/src/database/postgres/outbox_storage.rs").read_text()
    mysql = (root / "crates/adapters/src/database/mysql/outbox_storage.rs").read_text()
    scope = (root / "crates/adapters/src/database/outbox_scope.rs").read_text()
    pg_migration = (root / "database/migrations-pairs/20261121000001_kf04_durable_outbox.up.sql").read_text()
    mysql_migration = (root / "database/migrations-mysql/20261121000001_kf04_durable_outbox.sql").read_text()
    durable_tests = (root / "crates/adapters/tests/kf04_durable_outbox_tests.rs").read_text()
    pg_inbox = (root / "crates/adapters/src/database/postgres/inbox_storage.rs").read_text()
    mysql_inbox = (root / "crates/adapters/src/database/mysql/inbox_storage.rs").read_text()
    inbox_tests = (root / "crates/adapters/tests/kf04_durable_inbox_tests.rs").read_text()
    broker_publisher = (root / "crates/platform-services/src/events/broker_publisher.rs").read_text()
    event_envelope = (root / "crates/platform-services/src/events/event_envelope.rs").read_text()
    pg_backend = (root / "crates/adapters/src/database/postgres/tx.rs").read_text()
    mysql_backend = (root / "crates/adapters/src/database/mysql/tx.rs").read_text()
    check("KF04-SQL-001", "impl OutboxStorage for PgOutboxStorage" in pg
          and "impl OutboxStorage for MySqlOutboxStorage" in mysql,
          "Both SQL engines implement the new platform-services storage port")
    check("KF04-SQL-002", "FOR UPDATE OF o SKIP LOCKED" in pg
          and "FOR UPDATE SKIP LOCKED" in mysql,
          "Both adapters use row-lock skipping for concurrent claim workers")
    check("KF04-SQL-003", "clock_timestamp()" in pg
          and "UTC_TIMESTAMP(6)" in mysql
          and "_now_epoch_ms" in pg and "_now_epoch_ms" in mysql,
          "Durable claim and fencing decisions use each database's clock")
    check("KF04-SQL-004", "lease_expires_at_epoch_ms >" in pg
          and "lease_expires_at_epoch_ms >" in mysql
          and "FOR UPDATE" in pg and "FOR UPDATE" in mysql,
          "Fenced transitions lock the row and enforce the exclusive DB-clock expiry boundary")
    check("KF04-SQL-005", "SAVEPOINT" in pg and "ROLLBACK TO SAVEPOINT" in pg
          and "SAVEPOINT" in mysql and "ROLLBACK TO SAVEPOINT" in mysql,
          "Caller-owned batch append rolls back its own partial prefix using savepoints")
    check("KF04-SQL-006", "ON platform_outbox (tenant_scope_id, idempotency_key)" in pg_migration
          and "UNIQUE KEY uq_platform_outbox_idempotency (tenant_scope_id, idempotency_key)" in mysql_migration,
          "SQL idempotency uniqueness is tenant-scoped and consistent across both dialects")
    check("KF04-SQL-007", "tenant_filter" in scope and "tenant_id_for_record" in scope
          and "tenant_id = $2" in pg and "tenant_scope_id = COALESCE(?, tenant_scope_id)" in mysql,
          "Tenant-scoped adapter operations carry explicit tenant authorization filters")
    check("KF04-SQL-010", "set_transaction_tenant" in pg
          and "set_config('kelson.tenant_id', $1, true)" in pg
          and "transaction tenant context does not match" in pg,
          "PostgreSQL tenant scope is applied transaction-locally and conflicting caller context fails closed")
    check("KF04-SQL-011", "require_existing_tenant_context" in pg
          and "caller-owned domain transaction must establish its tenant context before domain writes" in pg
          and "missing_context_result" in durable_tests,
          "Caller-owned PostgreSQL domain transactions must establish tenant authority before earlier writes")
    check("KF04-SQL-008", "recover_expired_leases" in pg and "recover_expired_leases" in mysql
          and "Result<usize, OutboxStorageError>" in core
          and "failed to recover expired outbox leases" in worker,
          "Durable lease recovery propagates database failures through the relay")
    check("KF04-TEST-013", "postgres_durable_claim_order_expiry_and_transaction_rollback" in durable_tests
          and "mysql_durable_claim_order_expiry_and_transaction_rollback" in durable_tests,
          "Live PostgreSQL and MySQL tests cover claim order, expiry fencing and transaction rollback")
    check("KF04-TEST-014", "postgres_caller_transaction_savepoint_prevents_outbox_prefix_commit" in durable_tests
          and "mysql_caller_transaction_savepoint_prevents_outbox_prefix_commit" in durable_tests,
          "Live DB tests prove failed caller-owned append cannot leave a prefix after outer commit")
    check("KF04-TEST-015", "postgres_tenant_scope_isolation_and_concurrent_claims" in durable_tests
          and "mysql_tenant_scope_isolation_and_concurrent_claims" in durable_tests
          and "same_tenant_duplicate" in durable_tests and "cross_tenant_duplicate" in durable_tests,
          "Live DB tests cover tenant isolation, scoped idempotency and disjoint ownership under concurrent claims")
    memory_tests = (root / "crates/platform-services/tests/durable_outbox_tests.rs").read_text()
    adapter_memory_tests = (root / "crates/adapters/tests/outbox_inbox_tests.rs").read_text()
    check("KF04-TEST-016", "test_real_inmemory_outbox_store_uses_tenant_scoped_idempotency" in memory_tests
          and "test_idempotency_keys_are_tenant_scoped" in adapter_memory_tests,
          "Both in-memory outbox implementations have direct tenant-scoped idempotency regression tests")
    check("KF04-SQL-009", "PgOutboxStore" in pg and "MySqlOutboxStore" in mysql
          and "pub mod outbox_storage" in (root / "crates/adapters/src/database/postgres/mod.rs").read_text()
          and "pub mod outbox_storage" in (root / "crates/adapters/src/database/mysql/mod.rs").read_text(),
          "New fenced adapters are separate from the legacy event-pump store API")
    check("KF04-SQL-012", "fn renew_lease_fenced" in core and "renew_lease_fenced" in pg
          and "renew_lease_fenced" in mysql and "renew_lease_fenced" in adapter,
          "Every first-party outbox storage implementation exposes fenced lease renewal")
    check("KF04-SQL-013", "DeliveryStatus::Indeterminate" in pg and "DeliveryStatus::Indeterminate" in mysql
          and "record.delivery_status = DeliveryStatus::Indeterminate" in core
          and "record.delivery_status = DeliveryStatus::Indeterminate" in adapter,
          "Expired publishing leases become Indeterminate rather than blindly retrying")
    check("KF04-C04-001", "max_in_flight" in worker and "JoinSet" in worker
          and "claim_limit = self.config.batch_size.min(self.config.max_in_flight)" in worker,
          "Relay concurrency is bounded and does not claim more leases than it can run immediately")
    check("KF04-C04-002", "heartbeat.tick()" in worker and "publisher_timeout_ms" in worker
          and "renew_lease_fenced" in worker and "mark_indeterminate_fenced" in worker,
          "Every publish attempt has fenced heartbeat renewal and an ambiguity-safe hard deadline")
    check("KF04-C04-005", "relay_worker_renews_lease_during_long_running_publish" in (root / "crates/platform-services/tests/durable_outbox_tests.rs").read_text(),
          "Worker regression test exercises lease renewal during a long-running publish")
    check("KF04-C04-003", "trait BrokerTransport" in broker_publisher
          and "idempotency_key: event_id.to_string()" in broker_publisher
          and "topic: event.topic.clone()" in broker_publisher,
          "Provider-neutral broker adapter carries stable event identity and explicit topic")
    check("KF04-C04-004", "self.id.0.to_string()" in event_envelope,
          "Event idempotency identity is stable and independent of business payload")
    check("KF04-C03B-001", "enqueue_batch_in_transaction_scoped" in pg_backend
          and "platform_outbox" in pg_backend and "INSERT INTO outbox" not in pg_backend,
          "PostgreSQL canonical execution path appends fenced outbox records in its authenticated tenant scope")
    check("KF04-C03B-002", "enqueue_batch_in_transaction_scoped" in mysql_backend
          and "platform_outbox" in mysql_backend and "INSERT INTO outbox" not in mysql_backend,
          "MySQL canonical execution path appends fenced outbox records in its authenticated tenant scope")
    check("KF04-C03B-004", "enqueue_batch_in_transaction_scoped" in pg
          and "enqueue_batch_in_transaction_scoped" in mysql
          and "explicit tenant scope for tenant-owned caller-transaction appends" in pg
          and "explicit tenant scope for tenant-owned caller-transaction appends" in mysql,
          "Platform-capable adapters require explicit tenant scope for tenant-owned caller-transaction appends")
    check("KF04-C03B-003", "pub topic: String" in core and "with_topic" in core
          and "topic: row.try_get(\"topic\")" in pg and "topic: row.try_get(\"topic\")" in mysql
          and (root / "database/migrations-pairs/20261121000003_kf04_outbox_topic.up.sql").exists()
          and (root / "database/migrations-mysql/20261121000003_kf04_outbox_topic.sql").exists(),
          "Broker routing topic is persisted and upgraded without losing legacy routes")
    check("KF04-C05-001", "ON CONFLICT (tenant_scope_id, consumer_id, event_id) DO NOTHING" in pg_inbox
          and "uq_platform_inbox_event" in mysql_inbox
          and "payload_digest" in pg_inbox and "payload_digest" in mysql_inbox,
          "Durable inbox uses tenant-scoped unique event identity and payload/schema conflict checks")
    check("KF04-C05-002", "handler(&mut tx).await" in pg_inbox
          and "handler(&mut tx).await" in mysql_inbox
          and "enqueue_batch_in_transaction" in inbox_tests,
          "Inbox handler, domain writes and outbox append share one transaction")
    check("KF04-C05-003", "tx.rollback().await" in pg_inbox and "tx.rollback().await" in mysql_inbox
          and "rows_affected()" in pg_inbox and "rows_affected()" in mysql_inbox,
          "Inbox errors roll back and success requires exactly one terminal marker update")
    check("KF04-TEST-017", "postgres_inbox_deduplicates_conflicts_and_rolls_back_effects_atomically" in inbox_tests
          and "mysql_inbox_deduplicates_conflicts_and_rolls_back_effects_atomically" in inbox_tests,
          "Environment-gated PostgreSQL/MySQL inbox integration tests cover duplicate, conflict and rollback paths")
    check("KF04-TEST-018", "relay_worker_publishes_with_configured_bounded_concurrency" in (root / "crates/platform-services/tests/durable_outbox_tests.rs").read_text(),
          "Relay worker regression test covers bounded concurrent publishing")

    passed = sum(row["status"] == "PASS" for row in checks)
    failed = len(checks) - passed
    return {
        "phase": "KF-04",
        "increment": "CONT-03A through KF04-FINAL source candidate",
        "checks": checks,
        "summary": {"total": len(checks), "passed": passed, "failed": failed},
        "limitations": [
            "Source checks do not replace Rust compilation, Clippy, or runtime tests.",
            "PostgreSQL/MySQL live tests are environment-gated and must run against migrated servers.",
            "The separate legacy keel_event::OutboxStore remains implemented by PgOutboxStore/MySqlOutboxStore; canonical PostgresBackend/MySqlBackend now append to platform_outbox.",
            "Canonical caller-owned appends require explicit tenant scope; PostgreSQL additionally verifies the transaction-local tenant GUC.",
            "MySQL tenant enforcement depends on adapter composition and dedicated credentials; the engine has no native RLS.",
            "No concrete Kafka/NATS/RabbitMQ provider client exists in this repository; the broker transport contract is provider-neutral and requires a provider implementation plus live broker qualification.",
            "No live PostgreSQL/MySQL endpoints, credentials, Rust toolchain or rustfmt/Clippy executables are available in this environment.",
            "Performance, chaos, failover, query-plan, production telemetry and SLO acceptance require external runtime evidence; source checks cannot certify these."
        ],
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path.cwd())
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    report = inspect(args.root.resolve())
    text = json.dumps(report, indent=2)
    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(text + "\n")
    print(text)
    return 0 if report["summary"]["failed"] == 0 else 1

if __name__ == "__main__":
    raise SystemExit(main())
