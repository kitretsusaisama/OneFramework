# EGHIL — DATA ARCHITECTURE ALL-TO-ALL MASTER PLAN

**Document class:** Data-architecture master plan
**Date:** 2026-12-03
**Status:** PLAN COMPLETE - execution `NOT_RUN`
**Scope:** Data architecture - `eghil-runtime-data-plane`; `eghil-storage`; `eghil-transaction`; `eghil-scheduler`; `eghil-jobs`; `eghil-cache`; `eghil-query`; `eghil-search`; `eghil-export`; `eghil-realtime`; `eghil-buffer`; `eghil-pipeline`; `eghil-events`; `eghil-adapter-kit`; `crates/adapters` (PG/MySQL); `crates/kernel::data`; `crates/platform-services` events/persistence; `database` migrations/RLS; tenant data plane; durable execution. NOTE: `eghil-data`, `eghil-outbox`, `eghil-inbox` do NOT exist; `adapters/*` are manifest-only.
**Phase:** R6 (G5); links `DEEP-PLATFORM-DATA.md`, `TENANCY-ALL-TO-ALL-MASTER-PLAN.md`, `CONTROL-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`.
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)

---

## 1. Verified truth snapshot

| Fact | Value |
|---|---|
| Runtime data plane | `RuntimeSnapshot`+`SnapshotCell` CAS+`PinGuard`; `Generation` monotonic; `SnapshotHash`; `MAX_RETAINED=8`; `MAX_DRAIN=120`; no I/O |
| Storage | `StoragePort`+`ObjectWriter`; `TenantStoragePort`; `TenantStorageShard` `tenant/{id}/`; `DiskRegistry`; `EncryptedArtifactStorage` (PORT-ONLY); `tenant/`,`tenants/...`; `validate_dir_prefix`; `get_capped` CAP_LIMIT |
| Transaction | `eghil-transaction` port-only `TransactionPort`/`TxHandle`,`TxOptions`,`retry`,`advisory_lock`,`FOR UPDATE`; SQL in adapters; three tx abstractions (eghil-transaction vs platform-services vs eghil-execution) |
| D-53 single tx | domain + `DeltaStone` + `Audit` + `Outbox` + idempotency + guards; post-commit dispatch; `PostgresBackend`; `PgOutboxStorage` append in caller tx + savepoint; `PgInboxStorage::execute_once`; `PgTenant*` |
| Jobs | `JobStore`,`TenantJobStore`,`JobStoreAdmin`,`JobClaimStore`,`JobHandler`,`JobMiddleware`,`UniqueLock`,`Batch/Chain`, `JobClaimBroker`,`JobEngineRunner`,`PgJobStore` `FOR UPDATE SKIP LOCKED` + `claim_generation` + owner + lease + DB clock + fencing; `InMemoryJobStore` |
| Scheduler | `ScheduleRegistry`,`SchedulerRunner`,cron,`ScheduleLock`,`DurableScheduleStore`; `PgScheduleStore`/`MySqlScheduleStore`; occurrence UUIDv5; `claim_token`+`fence_epoch`; `misfire`; `tenant scoped_name` P/T; schedule->job enqueue; `ScheduleLock`/`UniqueLock` NOT SQL-backed in-crate |
| Outbox/Inbox | `eghil-events` `OutboxStore`,`OutboxPump`,`IdempotencyGate`(only InMemory; PG impls implement `IdempotencyPort` not `IdempotencyGate`); `eghil-events::OutboxStore` NO lease/fencing; `PgOutboxStore` no `FOR UPDATE SKIP LOCKED`; `PgOutboxStorage` fenced lease + `MAX_OUTBOX_LEASE/BATCH`; `PgInboxStorage` `ON CONFLICT`; `eghil.jobs.enqueue`; `platform_outbox`+`tenant_scope_id`; nil reserved; KF04; `PgOutboxStorage` vs `eghil-events` split |
| Cache | `CachePort`,`TenantCachePort`,`CacheService`,`SwappableCache`,`CacheLock`,`authorization_cache_key`,`cache_contract`; `t:{tenant}:`; NO built-in memory/Redis impl (`eghil-cache-memory/redis` manifest-only); `eghil-caching` name |
| Query | `eghil-query` builders + `Dialect` PG/MySQL + `Select`/`Insert`/`Update`/`Delete`/`Truncate::build_gated`; injection-safe `Ident`/`Value`; NO execution; `ReadProjection`; `CompiledWrite` |
| Search | `SearchEngine`+`InMemorySearchEngine`; `SearchDocument`,`Vector/Hybrid`; `eghil-search-pgvector` manifest-only; `VectorStoreDataAdapter` is `DataAdapter` not `SearchEngine`; NO PG impl |
| Realtime | `BroadcastHub`,`PresenceHub`,`ChannelAuthorizer`,tenant channels; single-node; `eghil-messaging-redis-streams` manifest-only; no durable realtime |
| Buffer/Pipeline | WAL checksums+`BoundedQueue`+`shed_level`,`decide`; `PipelineGraph`,processors,restricted-grammar policy,`TelemetryRouter`,`enforce_tenant_consistency`; `eghil-export` = TELEMETRY exporters not data export |
| Kernel data | `DataContract`,`DataClassification`,`DataValue`,`DataFilter`,`DataSchema`,`DataSource`,`DataProduct`,`owner_team`,`jurisdiction`; `kernel::data` pure |
| Adapters | `crates/adapters`; `adapter-kit`; `eghil-storage` `StoragePort` NO production adapter; `PostgresDataAdapter` in-memory reference!; `adapters/*` manifests not crates |
| PG/MySQL | `eghil_*`; `eghil.tenant_id`+RLS KF10; `eghil_platform`; `eghil_t_*`; MySQL no RLS + schema binding; migrations `migrations`,`migrations-pairs`,`migrations-mysql`,`tenant-migrations-mysql`,`rls`,`roles`, advisory lock 7259; `TenantGuardedPool`; `PgFencingAuthority`; `PgIdempotency` nil `PLATFORM_TENANT_SCOPE` |
| Fencing | `PgFencingAuthority`,`FencingToken`,`CoordinationScope`,`claim_generation`,`PgOutboxStorage` fenced, `PgScheduleStore`, `KF05`, `DistributedLock`,`LeaderElection`,`Fenced*`, Redis `RedisDistributedLock` |

## 2. Disposition

| Area | Decision | Tasks |
|---|---|---|
| Runtime data plane | canonical pinning; keep CAS | DA-01 |
| Storage | real `StoragePort` adapters; tenant shard; `EncryptedArtifactStorage` impl | DA-02..DA-03 |
| Transaction | unify to D-53 single-tx; keep `eghil-transaction` contract; document triple abstraction | DA-04 |
| Durable | keep PG `PostgresBackend`; MySQL parity; D-53 evidence | DA-05 |
| Jobs | durable fencing + tenant + worker + retry + batch/chain; `UniqueLock` SQL | DA-06..DA-07 |
| Scheduler | `DurableScheduleStore` PG/MySQL; `ScheduleLock` SQL; `scoped_name`; misfire; occurrence | DA-08 |
| Outbox | single fenced `OutboxStorage` (or reconcile `eghil-events::OutboxStore` no-fencing); `IdempotencyGate` durable PG/MySQL; tenant/nil | DA-09..DA-10 |
| Inbox | `PgInboxStorage` exactly-once-in-tx; ordered; DLQ `IntegrationConsumer` | DA-11 |
| Cache | built-in memory/Redis `CachePort`; `TenantCacheShard`; `SwappableCache`; `cache_contract` | DA-12 |
| Query | keep no-execution contract; PG/MySQL execution in adapters; dialect parity | DA-13 |
| Search | PG/pgvector `SearchEngine` impl; tenant | DA-14 |
| Realtime | redis adapter; durable; tenant channels | DA-15 |
| Buffer/Pipeline | keep; wire durable sinks; telemetry exporters | DA-16..DA-17 |
| Kernel data | contracts unchanged (pure) | DA-18 |
| Adapters | `eghil-storage` adapters; `PostgresDataAdapter` real sqlx; `adapter-kit` conformance | DA-19..DA-20 |
| PG/MySQL | `eghil_*`; KF10; fencing; tenant; migration pairs; `eghil_platform` | DA-21 |
| Migrations | pairs atomic; lock; pair filtering; `roles.sql`; `eghil_*` | DA-22 |

## 3. Task register (DA-01..DA-22)

| ID | Task | Acceptance | Gate |
|---|---|---|---|
| DA-01 | `SnapshotCell` canonical | serving uses it | G6 |
| DA-02 | `StoragePort` production adapters + tenant | real memory/local/S3 + `eghil-*` reconcile | G5 |
| DA-03 | `EncryptedArtifactStorage` impl | KF23; atomic publish | G5/G8 |
| DA-04 | Unify transaction contract | D-53; triple abstraction resolved | G5 |
| DA-05 | `PostgresBackend` D-53 evidence + MySQL parity | KER-03; KF04; `eghil_session_tenant` | G5 |
| DA-06 | `PgJobStore` fenced + tenant + worker + retry | claim-gen; lease; DB clock | G5 |
| DA-07 | `UniqueLock` SQL + batch/chain + broker | KF06 | G5 |
| DA-08 | `DurableScheduleStore` + `ScheduleLock` SQL | `materialize_due`; misfire; occurrence | G5 |
| DA-09 | `PgOutboxStorage` fenced canonical | `OutboxStorage`; `eghil_platform` | G5 |
| DA-10 | `IdempotencyGate` durable PG/MySQL | `IdempotencyPort` parity; `tenant_scope` | G5 |
| DA-11 | `PgInboxStorage` exactly-once + DLQ | `ON CONFLICT`; `execute_once_ordered`; `IntegrationConsumer` | G5 |
| DA-12 | `CachePort` memory+Redis impl + conformance | `TenantCacheShard`; `cache_contract` | G5 |
| DA-13 | `eghil-query` execution + dialect parity | PG/MySQL; `render_*` | G5 |
| DA-14 | `SearchEngine` PG/pgvector + tenant | `eghil-search-pgvector` | G5 |
| DA-15 | `eghil-realtime` redis + durable + tenant | `eghil-messaging-redis-streams` | G5 |
| DA-16 | `eghil-buffer` durable sinks + backpressure | WAL; `shed_level` | G5 |
| DA-17 | `eghil-pipeline` + `eghil-export` wiring | restricted policy; exporters | G8 |
| DA-18 | `kernel::data` contracts stable | pure; classification | G1 |
| DA-19 | `PostgresDataAdapter` real sqlx + `StoragePort` impl | no in-memory reference | G5 |
| DA-20 | `eghil-adapter-kit` conformance + manifests | `adapter.toml`; `RuntimeQualification` | G5/G8 |
| DA-21 | `eghil_*` KF10 + fencing + `eghil_platform` + tenant pools | RLS; MySQL schema | G4/G5 |
| DA-22 | Migration pairs + lock + `roles.sql` + `eghil_*` | atomic; reversible; ordered | G5/G8 |

## 4. Exit criteria

- `eghil_*` KF10 + fencing + tenant data plane; D-53 single-tx; KF04/KF05/KF06; KF23; no `eghil-*` naming for DB.
- No port-only data in hot path; real PG/MySQL adapters; `SnapshotCell`; cache/storage conformance; NO-REBUILD separate.
- Everything NOT_RUN at plan level; evidence required at execution.

---

**End of data architecture all-to-all master plan.**
