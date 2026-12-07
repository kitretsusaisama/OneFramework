# KF05 CONT-02 through CONT-06 — Source Implementation Record

**Status:** source implementation candidate assembled; NOT runtime-qualified and NOT production-accepted  
**Baseline:** KF05 CONT-01 source candidate  
**Scope:** canonical fencing, Redis coordination semantics, cache/jobs/scheduler integration, leader election, singleflight lifecycle and qualification assets.

## 1. Executive result

CONT-02 through CONT-06 now have source changes and a consolidated qualification contract. The implementation establishes a durable fencing authority abstraction and database adapters, passes an explicit coordination scope into fence allocation, protects database resource mutations by checking the currently authoritative epoch in the same transaction, replaces key-only job/scheduler release with acquisition handles, adds fenced leader coordination, and makes local singleflight cleanup cancellation-safe with a bounded follower-wait option.

This is not a release claim. The repository cannot currently be compiled from this environment: `cargo`, `rustc`, `rustfmt`, Redis, PostgreSQL and MySQL executables/endpoints are absent. In addition, the workspace manifest names `crates/build` but the supplied repository archive does not contain `crates/build/Cargo.toml`. That is a hard workspace-level build blocker and must be reconciled before Rust qualification.

## 2. CONT-02 — Canonical scope and durable fencing

### Source changes

- `CoordinationScope` distinguishes platform and tenant coordination.
- Tenant scope is length-prefixed when converted to a namespace, preventing separator ambiguity.
- `FencingToken` is a non-zero, bounded-by-backend typed generation.
- `FencingTokenAuthority` receives the typed scope and lock ID together; callers do not pass a pre-composed namespace that can accidentally omit tenant scope.
- `FencedLockCoordinator` composes admission lock acquisition with durable token allocation, revalidates the exact admission handle, then renews the exact durable generation after the Redis round trip so DB TTL starts from completed acquisition. Ambiguous renew/release outcomes drop admission and rely on the DB TTL as the final recovery boundary.
- PostgreSQL and MySQL implementations allocate monotonically increasing per-scope/per-lock epochs transactionally and store an authoritative database-clock lease expiry in the same row.
- Allocation is denied while the current durable lease is live. An expired lease is advanced to a new epoch under the same row lock; renew/release require the exact current epoch and a still-live lease.
- Protected-resource helpers lock and validate both the authoritative epoch and its live expiry, then hold a shared lock on the authority row through the business transaction's commit. A successor allocator/renewer/releaser must wait for that transaction; after expiry, the old token is denied even before a successor has been allocated.
- Migration `20261121000005_kf05_fencing_lease_expiry` expires any legacy counter-only rows at cutover so pre-upgrade tokens do not silently retain authority.
- PostgreSQL fencing tables use RLS. Tenant operations require the transaction-local `kelson.tenant_id` to match the typed UUID scope; platform namespace operations require `kelson_platform`.
- PostgreSQL reversible migration pair added under `database/migrations-pairs/`.

### Contract boundary

The caller MUST derive `CoordinationScope` from authenticated execution context. The caller MUST invoke `check_and_advance_resource_fence` in the same database transaction as the protected domain mutation. Passing the fence check in a separate transaction and then writing later is not safe.

The authority namespace must be stable for every writer of the same protected resource. Different lock IDs for the same resource create independent authority epochs and must not be used interchangeably as if they shared one ordered sequence.

### Limitations

- The traits use Rust return-position `impl Future` (static dispatch); they are not object-safe `dyn` ports.
- The durable authority row is locked by each protected-resource transaction through COMMIT. Transactions must be tightly bounded; external network calls inside them can block fencing lease turnover.
- Error values are still strings in the coordination ports; typed error categories remain follow-up work.
- PostgreSQL failover durability is a deployment contract, not proven by source code. Do not promote a replica that may omit an acknowledged epoch or lease-expiry commit.
- Resource-side checks hold the authority row until the caller commits. Protected transactions therefore need strict statement/transaction timeouts and bounded work; otherwise they can delay lease turnover. Keep external network calls outside that transaction.
- MySQL does not provide PostgreSQL-style row-level security. The MySQL adapter derives namespaces from typed scope, but a shared database credential is not a hard hostile-tenant isolation boundary. Use separate principals/credentials or a separately proven enforcement layer where tenants are adversarial.
- The database integration tests are authored and ignored by default; they were not run here.

## 3. CONT-03 — Redis adapter lifecycle and certainty

### Source changes

- Redis uses an asynchronous multiplexed connection.
- Lock admission, Redis-local generation allocation and lease write are one Lua operation.
- Lock and generation keys use a common hash tag for Redis Cluster slot co-location.
- Release and renewal compare the exact private acquisition token and local generation.
- `RedisLockCapabilities` explicitly reports that there is no bounded pool and Redis's local counter is not a durable resource-fencing authority.
- Transport failures are documented as potentially ambiguous: Redis may have applied the script before the client observed a timeout.

### Limitations

- The adapter has a multiplexed connection, not a bounded managed pool.
- No live reconnect, pool saturation, primary failover, timeout-after-command or network-partition test was run.
- The implementation intentionally does not claim that Redis fencing counters survive arbitrary asynchronous replication rollback.

## 4. CONT-04 — Cache, unique jobs and scheduler

### Source changes

- `UniqueLock` returns `UniqueLockLease`; release requires the exact handle.
- In-memory unique locks use per-acquisition tokens and monotonic deadlines.
- `UniqueMiddleware` associates lease metadata with the durable job ID rather than shared middleware state.
- Worker cache adapters convert the cache token to/from the opaque unique-job and scheduler handles and release using compare-token cache release.
- Scheduler one-server and overlap locks return exact `ScheduleLockLease` handles; stale handles cannot release successors.
- Worker startup rejects `KEEL_CLUSTER_MODE=1` when only the process-local cache lock backend is configured.

### Limitations

- The supplied worker example still uses an in-process cache implementation; its cluster mode guard is a fail-closed diagnostic, not a Redis deployment.
- Administrative force-release remains a separate policy/design requirement. It is not part of the ordinary unique-job/scheduler release flow.
- Unique-job lease renewal/heartbeat for jobs that can outlive their configured TTL is not yet wired into the worker heartbeat lifecycle. Configure TTL above the maximum permitted execution time until that integration exists.

## 5. CONT-05 — Leader election and singleflight

### Source changes

- `LeaderLease` has a unique private acquisition token, epoch and monotonic expiry.
- The in-memory leader-election reference refuses live re-campaign, requires exact lease identity for renew/resign and emits freshness-aware observations.
- `FencedLeaderCoordinator` composes a shared lock backend with the durable fencing authority. A leader observation is not authorization; protected mutations still validate the durable token.
- `SingleFlight` is explicitly process-local. A `LeaderGuard` publishes cancellation and removes the exact registry entry on future drop/panic, allowing followers to compete again.
- `execute_with_follower_timeout` lets followers stop waiting without promoting themselves while the original leader may still be running.

### Limitations

- `InMemoryLeaderElection` and `SingleFlight` are process-local reference implementations, not cluster-wide authorities.
- A concrete production leader backend must be constructed from a shared admission backend plus a durable fencing authority.
- Follower timeout returns an error; it does not cancel the original leader or launch a duplicate loader.

## 6. CONT-06 — Security and qualification assets

### Authored tests and guard coverage

- Unit tests cover stale lock release/renewal, same-holder reacquisition, monotonic fencing namespace behavior, leader turnover, stale leader operations, singleflight follower fan-out, cancellation and follower timeout.
- Ignored live Redis and PostgreSQL/MySQL integration tests are authored for execution in an infrastructure-enabled CI environment.
- The new source conformance guard checks CONT-02 through CONT-06 source invariants separately from the older CONT-01 guard.
- An operations runbook records required deployment assumptions, metric names, alerts, recovery steps and explicit non-claims.

### Not implemented or not executed

- No multi-process chaos or database failover test was executed.
- The new DB lease-expiry, active-lease denial, exact renewal/release and expired-token rejection tests are authored but remain ignored until live database endpoints are supplied.
- No benchmark suite or measured p50/p95/p99/throughput baseline was produced.
- No production metrics exporter, dashboard or alert rules were wired; the runbook defines the required telemetry contract only.
- No live PostgreSQL, MySQL or Redis environment was available.
- No Rust format, compile, Clippy, unit, integration or doc-test command could be run.

## 7. Release gates

KF05 remains **NOT_ACCEPTED_BLOCKED** until all of the following are evidenced:

1. Restore/fix the missing `crates/build` workspace member and run `cargo metadata` from the repository root.
2. Run format, all feature builds, Clippy and the full Rust test matrix on the declared Rust 1.92 toolchain.
3. Apply clean-install, upgrade and rollback migrations to supported PostgreSQL and MySQL versions.
4. Run concurrent fence-allocation and stale-resource-write tests under real database transactions.
5. Run Redis expiry, timeout-after-command, reconnect, saturation, cluster-slot and failover tests.
6. Run multi-process tests for unique jobs, scheduler guards and leader turnover.
7. Complete unique-job lease heartbeat/renewal for jobs that may exceed their TTL.
8. Prove MySQL tenant isolation for the production deployment model; typed namespace filtering alone is not RLS.
9. Add real metrics/exporter, dashboards, alerts, benchmarks and reviewed SLO thresholds.
10. Retain immutable logs/reports and obtain release-owner approval.
