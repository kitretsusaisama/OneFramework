# KF-05 — Distributed Coordination and Fenced Locks

**Status:** CONT-01 through CONT-06 source candidate assembled; runtime gates open; NOT ACCEPTED  
**Baseline:** repository candidate `eghil-platform-kf04-cont03-through-final-candidate`  
**Scope owner:** platform/runtime architecture  
**Release rule:** no distributed correctness claim until live multi-process, failover and resource-side fencing evidence exists.

## 1. Objective

Unify the platform's distributed coordination primitives so cache locks, unique-job admission, scheduler overlap guards, leader election and cache stampede suppression have explicit lease ownership, expiry, fencing, tenant isolation and failure semantics.

KF-05 does **not** promise that a Redis lock alone makes arbitrary side effects safe. A lease coordinates admission; a fencing token protects a resource only when that resource atomically rejects stale generations. Redis-generated counters can roll back under some replication/failover configurations, so they are not automatically a durable fencing authority.

## 2. Repository-grounded starting point

The source contains several partially overlapping mechanisms:

- `platform/eghil-cache`: `CachePort` atomic set-if-absent and compare-delete, `CacheLock`, `CacheGuard`, `CacheService::remember`, tenant-sharded cache keys.
- `platform/eghil-jobs`: `UniqueLock` and `UniqueMiddleware`; the KF05 source increment now returns/release exact acquisition handles.
- `examples/eghil-host-worker`: the KF05 source increment adapts cache compare-token release to the unique-job and scheduler handles; cluster mode is rejected while only process-local cache locking is configured.
- `crates/adapters/src/coordination/distributed_lock.rs`: in-memory and Redis lock implementations; the original lease keyed authority only to `holder_id` and used a synchronous Redis connection from async methods.
- `crates/adapters/src/coordination/leader_election.rs`: now has exact leader leases, freshness-aware observations and a fenced coordinator composition point.
- `crates/adapters/src/cache/singleflight.rs`: now has cancellation/panic cleanup and an optional follower-wait timeout; it remains process-local.

The Laravel feature audit marks LF-071 atomic locks/cache coordination as PARTIAL. This phase closes the underlying framework contract, not merely the parity label.

## 3. Core invariants

1. An acquisition is uniquely identified by `(lock_id, holder_id, lease_token, fencing_token)`; `holder_id` is diagnostic identity, not proof of the current acquisition.
2. Reacquiring under the same holder ID is a separate acquisition and is denied while the previous lease remains live. Re-entrancy, if ever supported, must be an explicit capability with depth semantics.
3. Release and renewal compare the exact acquisition token and fencing generation. A stale lease cannot mutate its successor.
4. Renewal is accepted only while the stored lease is live. Expired leases cannot be revived.
5. A fencing token must be monotonic at the authority boundary. Any protected database/resource mutation must atomically compare the presented token against its last accepted token.
6. A Redis `INCR` fencing counter is only monotonic within the persistence/failover guarantees of that Redis deployment. Where failover can lose acknowledged increments, it is not an acceptable sole authority for irreversible writes.
7. TTLs are positive and representable by all selected adapters. Zero, overflow and silent truncation fail closed.
8. A local-memory lock is process-local by contract. It cannot silently satisfy a multi-node deployment requirement.
9. Tenant-scoped locks carry tenant identity at the port boundary or use a derived namespace from authenticated context. Caller-supplied raw tenant strings are not authority.
10. Correctness-sensitive callers never use unconditional force-release. Administrative break-glass release is separate, authorized, audited and fenced.
11. Unique-job admission releases the exact lease it acquired; release-by-key is prohibited.
12. Singleflight followers have bounded wait/cancellation behavior. A panicked or cancelled leader cannot leave a permanent in-flight entry or indefinite waiter.
13. Leader election returns a lease/epoch. A former leader must be unable to commit protected work after lease turnover.
14. Coordination failures must be typed and observable before production; production startup must reject a local-only backend when cluster coordination is required.

## 4. Work breakdown

### CONT-01 — Baseline audit, threat model and contract (started)

- [x] Inventory cache locks, tenant cache shards, unique-job locks, Redis locks, leader election and singleflight.
- [x] Identify stale release/renewal, missing fencing, local-only fallbacks and async blocking risks.
- [x] Add unique per-acquisition identity and generation to the lock lease contract.
- [x] Harden the in-memory reference implementation against same-holder reacquisition and stale lease mutation.
- [x] Harden Redis acquisition with atomic lock admission + generation allocation and compare-token release/renewal.
- [x] Move Redis lock operations to a multiplexed async connection.
- [ ] Run Rust build, unit tests and feature-matrix tests.
- [ ] Run Redis integration tests, including lease expiry and successor safety.

### CONT-02 — Canonical coordination ports and durable fencing authority

- [x] Define typed `CoordinationScope` and non-zero `FencingToken`; make scope + lock ID a single authority-allocation input.
- [x] Add a TTL-bearing authority lease contract; acquire is denied while the same authority namespace has an unexpired lease.
- [x] Explicitly retain static dispatch via return-position `impl Future`; this is not an object-safe `dyn` port.
- [ ] Replace string error values with typed error categories and finish the capability contract for every backend.
- [x] Add PostgreSQL and MySQL row-based monotonic fencing authorities with overflow checks and database-clock lease expiry.
- [x] Revalidate the durable generation after the Redis admission round-trip; ambiguous renewal/release fails closed and preserves DB TTL as recovery boundary.
- [x] Deny overlapping active leases; exact-generation renew/release; reject expired tokens even before successor allocation.
- [x] Add forward and reversible migration to expire counter-only legacy rows during cutover.
- [x] Add resource-side authority-row locking and same-transaction fence checks for PostgreSQL/MySQL.
- [x] Renew durable authority after the Redis admission round-trip so the DB lease TTL starts from successful acquisition completion.
- [x] Add PostgreSQL tenant RLS and platform-role separation for fencing namespaces.
- [ ] Prove approved PostgreSQL/MySQL failover durability, MySQL hostile-tenant isolation, token exhaustion and duplicate/ambiguous request behavior against live systems.

### CONT-03 — Redis adapter correctness and lifecycle

- [x] Use an async multiplexed connection and expose backend capability reporting.
- [ ] Add a bounded managed connection pool and verified reconnect lifecycle.
- [x] Document Redis persistence/replication/failover constraints and Redis-local fence limitations.
- [x] Keep lock and generation keys in a common Redis Cluster hash slot; use one Lua script for admission + local generation.
- [x] Compare exact acquisition identity on release/renew and document ambiguous transport outcomes.
- [ ] Run timeout-after-command, reconnect, pool saturation, network partition and primary failover tests on live Redis.

### CONT-04 — Cache, unique-job and scheduler integration

- [x] Replace key-only `UniqueLock::release` with an opaque acquisition handle.
- [x] Remove token-free `force_release` from the normal unique-job worker release path.
- [x] Track unique-job handles per durable job ID and retain failure leases until expiry to prevent immediate overlapping retries.
- [x] Integrate scheduler one-server and overlap guards with exact acquisition handles.
- [x] Adapt example worker cache ports to compare-token release.
- [ ] Add unique-job lease renewal/heartbeat for handlers that can exceed their configured TTL.
- [ ] Implement separately authorized/audited administrative force-release.
- [x] Reject cluster-mode startup in the example worker while only process-local coordination is configured.

### CONT-05 — Leader election and singleflight lifecycle

- [x] Add exact leader lease identity, monotonically increasing local epoch, renewal and resign semantics to the in-memory reference.
- [x] Add a `FencedLeaderCoordinator` composition with shared admission lock + durable fencing authority.
- [x] Make leader-observation freshness explicit; observations are not authorization tokens.
- [x] Fix singleflight leader cancellation/panic cleanup with exact registry-entry removal.
- [x] Add bounded follower-wait timeout without promoting a follower while the original leader may still run.
- [x] Document process-local singleflight versus cross-process coordination and define error fan-out.
- [ ] Qualify multi-process leader turnover and connect a production leader lifecycle to the runtime worker.

### CONT-06 — Security, tenancy, resilience and performance qualification

- [x] Author in-memory race/turnover tests, ignored live Redis tests and ignored PostgreSQL/MySQL fence tests.
- [x] Add source conformance checks for scope derivation, database fence checks, Redis capabilities and exact handle integrations.
- [x] Add operations runbook with telemetry contract, failure recovery, role requirements and non-claims.
- [ ] Execute multi-process acquire/release/renew races with reused holder IDs.
- [ ] Execute live Redis expiry/reacquire/failover/partition/timeout/reconnect tests.
- [ ] Execute live PostgreSQL/MySQL tenant isolation and transaction-context leakage tests.
- [ ] Execute worker crash, process suspend/resume and stale leader protected-write tests.
- [ ] Produce contention, acquire-latency, renew-write-amplification, pool-saturation and hot-key benchmarks.
- [ ] Implement low-cardinality metrics, exporters, dashboards and alerts (runbook currently specifies the contract only).

### KF05-FINAL — Release acceptance

- [ ] Rust toolchain, all feature combinations, formatting, Clippy, unit/integration/doc tests pass.
- [ ] Redis and authoritative database integration suites pass on supported versions and topologies.
- [ ] Resource-side fence rejection is proven under concurrent lease turnover and failover.
- [ ] Unique jobs, scheduler guards, cache locks, singleflight and leader election pass end-to-end tests.
- [ ] Tenant isolation, chaos, load and recovery evidence is retained and reviewed.
- [ ] Production configuration rejects unsafe local-only fallback and documents the approved failure model.
- [ ] KF05 release owner signs the immutable evidence bundle.

## 5. CONT-02 through CONT-06 implementation record

See `docs/engineering/KF05_CONT02_06_IMPLEMENTATION.md` for source-level changes, contract semantics, limitations and exact release blockers. The new code adds typed scope + durable fencing, PostgreSQL/MySQL authority and resource checks, Redis capability reporting, exact job/scheduler lease handles, fenced leader composition, cancellation-safe process-local singleflight and a qualification runbook.

## 6. Known non-claims

- Rust compilation, formatting, Clippy, unit/integration/doc tests were not run: the execution environment has no Rust toolchain, and the supplied workspace also lacks the declared `crates/build` member.
- PostgreSQL, MySQL and Redis integration tests are authored but were not run against live endpoints.
- PostgreSQL failover continuity, MySQL hostile-tenant isolation, Redis failover, multi-process behavior, load/chaos and recovery are not proven.
- The Redis adapter reports no bounded managed connection pool and does not claim durable resource fencing.
- Unique-job TTL renewal/heartbeat is not yet integrated for jobs that may outlive their lease.
- Metrics exporter, dashboards, alerts and measured performance baselines are not implemented.
- KF05 is NOT ACCEPTED and the source candidate is not production-certified.
