#!/usr/bin/env python3
"""Source-conformance guard for KF05 CONT-01. This is not Rust/runtime proof."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import sys


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    root = args.root.resolve()

    lock_src = (root / "crates/adapters/src/coordination/distributed_lock.rs").read_text()
    redis_manifest = (root / "Cargo.toml").read_text()
    backlog = (root / "BACKLOG.md").read_text()
    phase_doc = (root / "docs/engineering/KF05_DISTRIBUTED_COORDINATION.md").read_text()
    audit_doc = (root / "docs/engineering/KF05_CONT01_BASELINE_AUDIT.md").read_text()
    tests = (root / "crates/adapters/tests/kf05_distributed_lock_tests.rs").read_text()
    redis_tests = (root / "crates/adapters/tests/kf05_redis_lock_tests.rs").read_text()

    checks = {
        "lease_has_fencing_generation": "pub fencing_token: u64" in lock_src,
        "lease_has_private_acquisition_token": "lease_token: String" in lock_src and "pub lease_token" not in lock_src,
        "lease_debug_redacts_token": 'field("lease_token", &"[REDACTED]")' in lock_src,
        "in_memory_same_holder_reacquire_denied": "Same-holder reacquisition is not re-entrancy" in lock_src,
        "release_compares_exact_lease_identity": "held.lease_token == lease.lease_token" in lock_src and "held.fencing_token == lease.fencing_token" in lock_src,
        "renew_rejects_expired_lease": "held.expires_at > now" in lock_src,
        "positive_ttl_validation": "ttl.is_zero()" in lock_src,
        "bounded_lock_and_holder_identifiers": "MAX_LOCK_ID_BYTES: usize = 512" in lock_src and "MAX_HOLDER_ID_BYTES: usize = 256" in lock_src,
        "redis_lock_admission_and_fence_atomic": "redis.call('INCR', KEYS[2])" in lock_src and "redis.call('SET', KEYS[1], ARGV[1] .. ':' .. tostring(fence), 'PX', ARGV[2])" in lock_src,
        "redis_lock_and_fence_keys_share_cluster_hash_tag": 'format!("{}{{{}}}:lease", self.prefix, slot)' in lock_src and 'format!("{}{{{}}}:fence", self.prefix, slot)' in lock_src,
        "redis_release_uses_acquisition_token": "redis.call('GET', KEYS[1]) == ARGV[1]" in lock_src,
        "redis_stored_lease_binds_token_and_fence": "tostring(fence)" in lock_src and 'format!("{}:{}", lease.lease_token, lease.fencing_token)' in lock_src,
        "redis_no_blocking_connection_mutex": "Mutex<redis::Connection>" not in lock_src and "MultiplexedConnection" in lock_src,
        "redis_connection_is_async_multiplexed": "redis::aio::MultiplexedConnection" in lock_src and "get_multiplexed_async_connection" in lock_src,
        "redis_async_feature_enabled": 'features = ["script", "tokio-comp"]' in redis_manifest,
        "integration_tests_authored": "stale_lease_cannot_release_or_renew_new_owner" in tests,
        "live_redis_test_authored_and_explicitly_gated": "requires a live Redis endpoint via REDIS_URL" in redis_tests and "fencing_token > stale.fencing_token" in redis_tests,
        "kf05_backlog_defined": "## KF-05 — Distributed Coordination and Fenced Locks" in backlog,
        "kf05_rfc_present": "## 3. Core invariants" in phase_doc,
        "baseline_threat_model_present": "Threat scenarios" in audit_doc,
    }
    passed = sum(checks.values())
    report = {
        "contract_id": "KF05-DISTRIBUTED-COORDINATION-v1",
        "phase": "KF-05",
        "increment": "CONT-01",
        "status": "SOURCE_PASS" if passed == len(checks) else "SOURCE_FAIL",
        "checks_passed": passed,
        "checks_total": len(checks),
        "checks": checks,
        "limitations": [
            "Source checks do not prove Rust compilation or test execution.",
            "Redis integration and failover were not run by this guard.",
            "The Redis counter is not claimed as a durable fence under arbitrary failover.",
            "Resource-side fencing and UniqueLock/scheduler integrations remain open.",
        ],
    }
    output = json.dumps(report, indent=2) + "\n"
    if args.report:
        destination = args.report if args.report.is_absolute() else root / args.report
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_text(output)
    print(output, end="")
    return 0 if passed == len(checks) else 1


if __name__ == "__main__":
    raise SystemExit(main())
