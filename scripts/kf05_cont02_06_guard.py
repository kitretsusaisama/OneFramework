#!/usr/bin/env python3
"""Source-conformance guard for KF05 CONT-02..CONT-06; not runtime proof."""
from __future__ import annotations

import argparse
import json
from pathlib import Path


def read(root: Path, relative: str) -> str:
    path = root / relative
    if not path.is_file():
        return ""
    return path.read_text(encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    root = args.root.resolve()

    fencing = read(root, "crates/adapters/src/coordination/fencing.rs")
    pg = read(root, "crates/adapters/src/database/postgres/fencing.rs")
    mysql = read(root, "crates/adapters/src/database/mysql/fencing.rs")
    redis = read(root, "crates/adapters/src/coordination/distributed_lock.rs")
    leader = read(root, "crates/adapters/src/coordination/leader_election.rs")
    singleflight = read(root, "crates/adapters/src/cache/singleflight.rs")
    jobs = read(root, "platform/eghil-jobs/src/lib.rs")
    scheduler = read(root, "platform/eghil-scheduler/src/lib.rs")
    worker = read(root, "examples/eghil-host-worker/src/main.rs")
    pg_migration = read(root, "database/migrations/20261121000004_kf05_fencing.sql")
    pg_up = read(root, "database/migrations-pairs/20261121000004_kf05_fencing.up.sql")
    pg_down = read(root, "database/migrations-pairs/20261121000004_kf05_fencing.down.sql")
    pg_expiry = read(root, "database/migrations/20261121000005_kf05_fencing_lease_expiry.sql")
    pg_expiry_up = read(root, "database/migrations-pairs/20261121000005_kf05_fencing_lease_expiry.up.sql")
    pg_expiry_down = read(root, "database/migrations-pairs/20261121000005_kf05_fencing_lease_expiry.down.sql")
    mysql_expiry = read(root, "database/migrations-mysql/20261121000005_kf05_fencing_lease_expiry.sql")
    db_tests = read(root, "crates/adapters/tests/kf05_fencing_authority_tests.rs")
    redis_tests = read(root, "crates/adapters/tests/kf05_redis_lock_tests.rs")
    implementation_doc = read(root, "docs/engineering/KF05_CONT02_06_IMPLEMENTATION.md")
    runbook = read(root, "docs/runbooks/KF05_COORDINATION_OPERATIONS.md")
    backlog = read(root, "BACKLOG.md")

    checks = {
        # CONT-02 canonical contract and durable authority
        "scope_and_lock_id_are_bound_together": "authority_namespace(&self, lock_id" in fencing and "self.authority.allocate(&scope, lock_id, ttl)" in fencing,
        "fencing_authority_has_ttl_and_exact_renew_release": "ttl: std::time::Duration" in fencing and "fn renew(" in fencing and "fn release(" in fencing,
        "tenant_scope_is_length_prefixed": 'format!("t:{}:{tenant}", tenant.len())' in fencing,
        "fencing_token_rejects_zero": "if epoch == 0" in fencing,
        "fencing_namespace_validated_before_admission": 'validate_component("scoped coordination lock id"' in fencing or 'scope.authority_namespace(lock_id)?' in fencing,
        "fenced_coordinator_revalidates_lease_after_allocation": "self.lock.renew(&lease).await" in fencing,
        "fenced_coordinator_renews_durable_authority_after_admission_round_trip": "self.authority.renew(&scope, lock_id, fencing_token, ttl).await" in fencing,
        "fenced_lease_preserves_unscoped_resource_lock_id": "pub fn backend_lock_id" in fencing and 'assert_eq!(first.lock_id(), "invoice:7")' in fencing,
        "postgres_transactional_counter_upsert": "ON CONFLICT (namespace) DO UPDATE" in pg and "RETURNING last_epoch" in pg,
        "postgres_active_lease_blocks_reallocation": "lease_expires_at <= clock_timestamp()" in pg and ".fetch_optional(&mut **tx)" in pg,
        "postgres_exact_generation_renew_and_release": "AND last_epoch = $2" in pg and "pub async fn renew_in_transaction" in pg and "pub async fn release_in_transaction" in pg,
        "postgres_resource_check_holds_and_checks_live_authority_row": "FOR SHARE" in pg and "lease_expires_at > clock_timestamp()" in pg and "check_and_advance_resource_fence" in pg,
        "postgres_requires_same_tenant_context": "current_setting('eghil.tenant_id', true)" in pg and "mismatched" in pg,
        "postgres_platform_scope_requires_platform_role": "role != \"eghil_platform\"" in pg,
        "postgres_fencing_tables_enable_rls": "ENABLE ROW LEVEL SECURITY" in pg_migration and "tenant_or_platform_fence_counters" in pg_migration,
        "postgres_tenant_rls_derives_from_current_tenant": "kelson_current_tenant()" in pg_migration,
        "mysql_transactional_active_lease_allocation": "INSERT IGNORE INTO keel_coordination_fence_counters" in mysql and "lease_expires_at <= UTC_TIMESTAMP(6)" in mysql,
        "mysql_exact_generation_renew_and_release": "pub async fn renew_in_transaction" in mysql and "pub async fn release_in_transaction" in mysql and "last_epoch = ?" in mysql,
        "mysql_resource_check_holds_and_checks_live_authority_row": "FOR SHARE" in mysql and "lease_expires_at > UTC_TIMESTAMP(6)" in mysql and "check_and_advance_resource_fence" in mysql,
        "mysql_scope_is_derived_from_typed_contract": "scope.authority_namespace(lock_id)" in mysql and "scope.namespace()?" in mysql,
        "postgres_reversible_migration_up_and_down_exist": bool(pg_up and pg_down and "DROP TABLE" in pg_down),
        "postgres_and_mysql_lease_expiry_migrations_exist": "lease_expires_at" in pg_expiry and "lease_expires_at" in mysql_expiry,
        "lease_expiry_migration_has_reversible_pair": bool(pg_expiry_up and pg_expiry_down and "DROP COLUMN" in pg_expiry_down),
        "live_database_tests_cover_lease_semantics": "requires migrated PostgreSQL" in db_tests and "requires migrated MySQL" in db_tests and "authority.release(&scope, &lock_id, first)" in db_tests and "authority.renew(&scope, &lock_id, first" in db_tests,
        # CONT-03 Redis contract and honest capability reporting
        "redis_multiplexed_async_connection": "redis::aio::MultiplexedConnection" in redis and "get_multiplexed_async_connection" in redis,
        "redis_acquire_is_atomic_lua": "redis.call('INCR', KEYS[2])" in redis and "redis.call('SET', KEYS[1]" in redis,
        "redis_cluster_keys_share_hash_tag": 'format!("{}{{{}}}:lease", self.prefix, slot)' in redis and 'format!("{}{{{}}}:fence", self.prefix, slot)' in redis,
        "redis_capabilities_do_not_claim_pool_or_durable_fence": "bounded_connection_pool: false" in redis and "managed_reconnect: false" in redis and "durable_resource_fencing: false" in redis,
        "redis_ambiguous_outcome_is_documented": "ambiguous outcome" in redis and "Do not blindly retry" in redis,
        "live_redis_turnover_test_is_authored": "requires a live Redis endpoint via REDIS_URL" in redis_tests and "stale release" in redis_tests,
        # CONT-04 exact job/scheduler ownership and worker fail-closed mode
        "unique_job_lease_is_opaque_and_redacted": "pub struct UniqueLockLease" in jobs and 'field("token", &"[REDACTED]")' in jobs,
        "unique_lock_release_requires_handle": "fn release(&self, lease: &UniqueLockLease)" in jobs,
        "unique_job_tracks_lease_by_durable_job_id": "HashMap<uuid::Uuid, (UniqueLockLease" in jobs,
        "scheduler_release_requires_exact_handle": "fn release(&self, lease: &ScheduleLockLease)" in scheduler,
        "scheduler_stale_handle_test_exists": "stale_scheduler_handle_cannot_release_successor" in scheduler,
        "worker_cache_adapters_use_compare_token_release": "self.cache.release_lock(" in worker,
        "cluster_mode_rejects_local_coordination": "cluster_mode_enabled" in worker and "process-local cache" in worker,
        # CONT-05 leader and singleflight lifecycle
        "leader_lease_has_exact_private_token": "lease_token: String" in leader and 'field("lease_token", &"[REDACTED]")' in leader,
        "leader_observation_has_freshness_contract": "pub fn is_fresh" in leader,
        "fenced_leader_composes_durable_authority": "FencedLockCoordinator<L, A>" in leader and "self.locks.acquire" in leader,
        "singleflight_guard_cleans_up_cancelled_leader": "impl<V: Clone + Send + Sync + 'static> Drop for LeaderGuard" in singleflight and "FlightResult::Cancelled" in singleflight,
        "singleflight_follower_timeout_does_not_promote": "execute_with_follower_timeout" in singleflight and "singleflight follower wait timed out" in singleflight,
        "singleflight_is_declared_process_local": "process-local" in singleflight and "not a distributed lock" in singleflight,
        "singleflight_timeout_test_exists": "follower_wait_timeout_does_not_cancel_or_duplicate_leader" in singleflight,
        # CONT-06 evidence/operational constraints
        "implementation_record_present": bool(implementation_doc) and "NOT_ACCEPTED_BLOCKED" in implementation_doc,
        "operations_runbook_present": bool(runbook) and "Operational telemetry contract" in runbook and "Recovery procedures" in runbook,
        "backlog_records_open_runtime_gates": "NOT ACCEPTED" in backlog and "missing `crates/build`" in backlog,
        "docs_record_db_lease_expiry_and_bounded_transactions": "database-clock lease expiry" in implementation_doc and "Keep this transaction bounded" in runbook,
        "mySQL_rls_limitation_is_explicit": "MySQL does not provide PostgreSQL-style row-level security" in implementation_doc,
        "metrics_not_misrepresented_as_implemented": "metrics exporter" in implementation_doc.lower() and "Not implemented or not executed" in implementation_doc,
    }
    passed = sum(checks.values())
    report = {
        "contract_id": "KF05-CONT-02-06-SOURCE-CONFORMANCE-v1",
        "phase": "KF-05",
        "increments": ["CONT-02", "CONT-03", "CONT-04", "CONT-05", "CONT-06"],
        "status": "SOURCE_PASS_WITH_OPEN_RUNTIME_GATES" if passed == len(checks) else "SOURCE_FAIL",
        "checks_passed": passed,
        "checks_total": len(checks),
        "checks": checks,
        "runtime_status": "NOT_RUN",
        "blockers": [
            "cargo/rustc/rustfmt are unavailable in the execution environment",
            "workspace references missing crates/build/Cargo.toml",
            "PostgreSQL, MySQL and Redis live services are unavailable",
            "no measured performance benchmark, multi-process chaos run or failover proof",
            "MySQL tenant isolation with a shared credential is not database-enforced RLS",
            "unique-job heartbeat/renewal, Redis bounded pool/reconnect, typed coordination errors and deployed metrics remain open",
            "database lease-expiry migrations and DB integration tests are authored but have not been executed",
        ],
        "limitations": [
            "This script validates source presence and invariants only; it does not compile or execute Rust code.",
            "Ignored live integration tests are authored but have not been executed.",
            "Passing this guard is not runtime qualification or production acceptance.",
        ],
    }
    output = json.dumps(report, indent=2) + "\n"
    if args.report:
        destination = args.report if args.report.is_absolute() else root / args.report
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_text(output, encoding="utf-8")
    print(output, end="")
    return 0 if passed == len(checks) else 1


if __name__ == "__main__":
    raise SystemExit(main())
