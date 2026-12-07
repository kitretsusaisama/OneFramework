# KF05 Coordination Operations Runbook

**Status:** operational design record; production enablement blocked pending runtime qualification.

## 1. Startup and backend selection

- Treat `InMemoryDistributedLock`, `InMemoryLeaderElection`, `MemoryUniqueLock`, `MemoryScheduleLock`, and `SingleFlight` as process-local implementations.
- A multi-node service must use a shared admission backend. Do not silently fall back to process-local locking.
- The host-worker example supports `KEEL_CLUSTER_MODE=1` as a guard and fails startup while its cache lock backend is process-local. This is a safety stop, not a complete Redis production wiring.
- The Redis adapter currently reports `bounded_connection_pool=false` and `durable_resource_fencing=false`. Do not infer otherwise from the fact that it uses multiplexed connections and Lua.

## 2. Fencing authority rules

- Derive `CoordinationScope` only from authenticated execution context. Do not accept a tenant scope from an untrusted request body/header without authorization.
- Keep the same scope + lock ID authority namespace for every writer of a protected resource.
- Pass the returned `FencingToken` to the resource-side check.
- Treat the durable DB lease expiry as the authoritative lease; Redis lock TTL is admission support only.
- Call `check_and_advance_resource_fence` in the SAME transaction as the business mutation and commit them together.
- Keep this transaction bounded. The authority row is held through commit so a long-running transaction can delay successor allocation/renewal/release. Never make external network calls while holding it.
- If the token check fails, abort the transaction. Do not catch the error and commit unrelated partial writes.
- Never use a Redis-local generation as the sole fence for an irreversible database write.

## 3. Database durability assumptions

### PostgreSQL

- Use the `kelson_tenant` role with `kelson.tenant_id` set transaction-locally for tenant scope. The fencing table RLS policy denies absent/mismatched tenant context.
- Platform-scope fencing requires the dedicated `kelson_platform` role.
- Keep the authority row in the same authoritative database as resource-side checks.
- Apply migration `20261121000005_kf05_fencing_lease_expiry`. It expires legacy counter-only rows at cutover; workers holding pre-upgrade tokens must reacquire.
- Use database-clock expiry checks. Do not derive durable lease liveness from application-node clocks.
- For automatic failover, configure and rehearse a synchronous durability policy that prevents promotion of a replica missing acknowledged fencing commits. Local `synchronous_commit` alone is not evidence of safe promotion; topology and promotion policy must be included in the acceptance evidence.
- Do not restore an older database snapshot and resume accepting the same fencing namespaces. Recovery must preserve or safely advance fencing epochs before writers are admitted.

### MySQL

- The adapter uses InnoDB transactions and serializes allocation on one counter row per authority namespace. The row carries both the monotonic epoch and `lease_expires_at`; allocation is denied while a lease remains live. The locking-read syntax requires MySQL 8.0.1 or newer; the migration's enforced CHECK constraints require MySQL 8.0.16 or newer.
- Apply MySQL migration `20261121000005_kf05_fencing_lease_expiry`. Existing counter rows are expired at cutover; old tokens must not be reused.
- Protected-resource checks hold the authority row until transaction commit, so enforce strict transaction timeouts and keep all external calls outside the transaction.
- Namespace derivation is tenant-aware at the adapter boundary, but MySQL has no native RLS equivalent in this implementation. A shared credential can query other namespace rows if application SQL is bypassed. For hostile-tenant isolation, use per-tenant database principals/credentials or implement and independently verify an appropriate database-side boundary before production.
- Configure redo/binlog durability and promotion policy so an acknowledged counter update cannot be lost on failover. Record the exact server version, storage settings and replication mode in release evidence.

## 4. Redis failure handling

- A timeout or connection reset after an acquire script is an ambiguous outcome. Do not immediately issue a second acquisition attempt under a new identity.
- Reconcile the exact key/token where possible; otherwise allow the lease TTL to expire before retrying.
- Redis lease expiry/turnover is admission control only. Protected resources still validate the durable DB fence.
- Verify lock and counter keys remain in the same Redis Cluster hash slot after any prefix/configuration change.
- Before production, test primary failover with lost acknowledged writes, reconnect, network partition and pool saturation. This repository does not currently contain a bounded Redis pool implementation.

## 5. Operational telemetry contract

The following low-cardinality counters/gauges/events are required before production. Do not label metrics with raw tenant IDs, lock IDs, user IDs, job IDs or resource keys.

| Signal | Type | Meaning |
|---|---|---|
| `coordination_acquire_total` | Counter | Acquire attempts by backend/outcome |
| `coordination_contention_total` | Counter | Valid acquisition denied because a lease is active |
| `coordination_lease_lost_total` | Counter | Renew/release did not match the active lease |
| `coordination_renewal_failure_total` | Counter | Renewal error or unknown result |
| `coordination_fence_rejected_total` | Counter | Protected resource rejected a stale/invalid epoch |
| `coordination_indeterminate_total` | Counter | Transport result may have applied but acknowledgement was lost |
| `coordination_active_leases` | Gauge | Active leases by backend/class, not by key |
| `coordination_lease_ttl_seconds` | Histogram | Configured/observed lease duration distribution |
| `coordination_leader_epoch` | Gauge/event | Current epoch; emit identity only in access-controlled logs |
| `singleflight_follower_wait_seconds` | Histogram | Time spent waiting for an in-process leader |

### Alert conditions

- Any sustained increase in `coordination_fence_rejected_total` indicates stale workers, lock TTL mis-sizing or caller misuse.
- Any non-zero `coordination_indeterminate_total` requires reconciliation and must not trigger blind retries.
- A spike in lease-lost/renewal failures indicates backend latency, network issues, TTL misconfiguration or stale ownership.
- Alert on lock contention only against workload-specific baselines; contention alone is not necessarily an incident.
- Page on missing fencing authority/database availability when protected writes are enabled. Fail closed rather than bypassing the fence.

## 6. Recovery procedures

### Unknown Redis acquire outcome

1. Stop the caller from entering protected work.
2. Do not blindly retry.
3. If a safe exact-key reconciliation exists, inspect whether the lease is still present without exposing the token in logs.
4. Otherwise wait at least the configured TTL plus safety margin, then retry with a fresh acquisition identity.
5. Protected work still requires a database-issued fencing token.

### Stale fencing rejection

1. Abort the caller's business transaction.
2. Record a redacted structured event with backend, operation class and epoch values only where access controls permit.
3. Verify the worker no longer acts on the old lease.
4. Re-read durable state and retry the business operation only if it is idempotent and still valid.

### Database failover or restore

1. Disable new protected writes if the new primary's fencing epoch continuity is uncertain.
2. Verify promotion/restore retained every acknowledged counter commit.
3. If continuity cannot be proven, advance affected authority namespaces under exclusive maintenance control before admitting writers.
4. Run stale-token rejection probes against the new primary.
5. Re-enable writes only after evidence is retained and the release/on-call owner approves.

## 7. Production checklist

- [ ] Rust workspace metadata succeeds; missing `crates/build` is resolved.
- [ ] Rust 1.92 compile/format/Clippy/test matrix passes.
- [ ] PostgreSQL and MySQL migrations/upgrades/rollbacks, including `20261121000005`, pass.
- [ ] Concurrent DB fencing and stale-write integration tests pass.
- [ ] Redis live timeout/reconnect/cluster/failover matrix passes.
- [ ] Unique-job heartbeat is integrated for long-running handlers.
- [ ] MySQL tenant-isolation model is independently approved.
- [ ] Metrics, dashboards, alerts and SLOs are actually deployed.
- [ ] Multi-process chaos and benchmark evidence is retained.
- [ ] Canary, rollback and restore/failover rehearsals are approved.
