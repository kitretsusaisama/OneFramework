# KELSON — DATA ARCHITECTURE DEEP PLAN

**Document class:** Deep data-architecture plan
**Date:** 2026-12-03
**Status:** PLAN COMPLETE - execution `NOT_RUN`
**Scope:** Deep tasks DD-S1..DD-S12 for data architecture.
**Maps:** DA-01..DA-22 in `DATA-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`; `DEEP-PLATFORM-DATA.md`; `DEEP-R6-DURABLE.md`.

---

## 1. Deep task map

| Task | Deep task | Anchors | Gate |
|---|---|---|---|
| DD-S1 | Runtime data-plane deep | `keel-runtime-data-plane::{cell,snapshot}` `SnapshotCell`,`PinGuard`,CAS,`Generation`,`SnapshotHash` | G6 |
| DD-S2 | Storage + artifact deep | `keel-storage`,`StoragePort`,`ObjectWriter`,`TenantStorage*`,`EncryptedArtifact*`,`DiskRegistry`,`validate_dir_prefix`,`get_capped`,`keel-storage-*` | G5 |
| DD-S3 | Transaction + D-53 deep | `keel-transaction`,`keel-execution::ExecutionBackend`,`PostgresBackend`,`PgUnit`,`TxOptions`,`PgTenant*`,`COMMIT` invariants,KER-03 | G5 |
| DD-S4 | Jobs durable deep | `keel-jobs`,`PgJobStore`,`JobStore*`,`claim_generation`,`lease`,`SKIP LOCKED`,`JobClaimBroker`,`JobEngineRunner`,`UniqueLock`,batch/chain | G5 |
| DD-S5 | Scheduler durable deep | `keel-scheduler`,`DurableScheduleStore`,`PgScheduleStore`,`ScheduleLock`,`materialize_due`,`occurrence_identity`,`misfire`,`scoped_name` | G5 |
| DD-S6 | Outbox fenced deep | `keel-events`,`OutboxStore`,`OutboxPump`,`PgOutboxStore`,`PgOutboxStorage`,`tenant_scope_id`,KF04,`kelson_platform`,`PgOutboxStorage::enqueue_batch_in_transaction*` | G5 |
| DD-S7 | Idempotency + inbox deep | `IdempotencyGate`,`IdempotencyPort`,`PgIdempotency`,`PgInboxStorage`,`execute_once`,`ON CONFLICT`,`tenant_scope`,`IntegrationConsumer`,`DeadLetterSink` | G5 |
| DD-S8 | Cache + tenant deep | `keel-cache`,`CachePort`,`TenantCachePort`,`CacheService`,`SwappableCache`,`CacheLock`,`TenantCacheShard`,`cache_contract`,`authorization_cache_key`,`keel-caching`,`keel-cache-*` | G5 |
| DD-S9 | Query deep | `keel-query`,`Dialect`,`PostgresDialect`,`MySqlDialect`,`Select`,`Insert`,`Update`,`Delete`,`Truncate::build_gated`,`Ident`,`Value`,`ReadProjection`,no-execution,adapters execution | G5 |
| DD-S10 | Search + realtime deep | `keel-search`,`SearchEngine`,`InMemorySearchEngine`,`Vector/Hybrid`,`keel-search-pgvector`,`keel-realtime`,`BroadcastHub`,`ChannelAuthorizer`,tenant channels,`keel-messaging-redis-streams` | G5 |
| DD-S11 | Buffer + pipeline + adapters deep | `keel-buffer`,`Wal`,`BoundedQueue`,`shed_level`,`keel-pipeline`,`PipelineGraph`,restricted policy,`keel-export`,`keel-adapter-kit`,`adapters`,`PostgresDataAdapter`,`DataAdapter` | G5/G8 |
| DD-S12 | PG/MySQL + migrations + fencing deep | `kelson_*`,KF10,RLS,`kelson_platform`,`kelson_t_*`,`TenantGuardedPool`,`MySqlTenantPool`,`PgFencingAuthority`,`database/migrations*`,`roles.sql`,advisory lock 7259,`kelson.jobs.enqueue`,`PLATFORM_TENANT_SCOPE` nil,`kernel::data` | G4/G5/G8 |

## 2. Exit criteria

- `kelson_*` KF10 + fencing + tenant data plane; D-53; KF04/05/06/23; `SnapshotCell`; `kernel::data` pure; no `keel-*` DB naming.
- Real PG/MySQL adapters; no in-memory reference in production; no port-only in hot path; migration pairs atomic; NOT_RUN until executed.

---

**End of data architecture deep plan.**
