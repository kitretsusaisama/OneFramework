# EGHIL — PLATFORM LAYER DEEP PLAN: DATA / DURABLE / MESSAGING / STORAGE

**Document class:** Deep platform plan
**Date:** 2026-12-02
**Status:** PLAN COMPLETE — execution `NOT_RUN`
**Scope:** `platform/` data & durable crates: eghil-transaction, eghil-storage, eghil-cache, eghil-events, eghil-jobs, eghil-scheduler, eghil-pipeline, eghil-buffer, eghil-search, eghil-export, eghil-realtime, eghil-runtime-data-plane
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Register:** [`PLATFORM-ALL-TO-ALL-MASTER-PLAN.md`](../PLATFORM-ALL-TO-ALL-MASTER-PLAN.md)

---

## 1. Deep task map

### DP-DATA-S1 — Outbox + inbox durability
- **Anchors:** `eghil-events/src/domain.rs:191 OutboxStore`, `:203 InMemoryOutbox`, `src/integration.rs:25`, `lib.rs:314 OutboxPump`; durable impl `adapters/src/database/postgres/outboxstore.rs:25` (plain `published=false` claim, **no lease/SKIP LOCKED fencing**), `mysql/outboxstore.rs`, `crates/adapters/src/messaging/outbox.rs` (fenced in-memory + inbox dedupe).
- **Tasks:** fence `OutboxStore` port (lease token + epoch); fenced claim on PG (`FOR UPDATE SKIP LOCKED` + epoch); durable inbox port (in-memory dedupe is process-local); idempotency gate durable.
- **Acceptance:** crash-safe at-least-once; no double-read; inbox dedupe survives restart.

### DP-DATA-S2 — Job durable execution
- **Anchors:** `eghil-jobs/src/lib.rs:100 DurableJob`, `:622 JobStore`, `:725 TenantJobStore`, `:643-853` fencing defaults; `claim_broker.rs:440 JobClaimBroker`, `:173 HeartbeatPolicy`; adapters `postgres/jobstore.rs:92-312` (SKIP LOCKED :186, renew :249, complete :285, fail :312).
- **Tasks:** cluster-safe unique lock (`UniqueLock` in-memory is explicitly not distributed, `lib.rs:2130-2131`); sweeper/backoff contract; durable `TenantJobStore` impls.
- **Acceptance:** leases fenced, fail-closed defaults, cross-node claims.

### DP-DATA-S3 — Scheduler durability
- **Anchors:** `eghil-scheduler/src/lib.rs:28,380,643`, `src/cron.rs:17 CronExpr`; `durable.rs:92 DurableScheduleStore`, `:48 ScheduleOccurrenceClaim`; `MemoryScheduleLock` `:330`.
- **Tasks:** cluster `on_one_server` lock; durable store impls in adapters.
- **Acceptance:** single scheduler instance per fleet region.

### DP-DATA-S4 — Storage / cache / transaction adapters
- **Anchors:** `eghil-storage/src/lib.rs:55 StorageClass, :68 StoragePort, :137 ObjectWriter, :179 TenantStoragePort, :236 TenantStorageShard, :375 DiskRegistry`; `eghil-cache/src/lib.rs:20,47,70,95; service.rs:45; swappable.rs:28`; `eghil-transaction/src/lib.rs:15,66,107`.
- **Tasks:** implement adapter contracts in `adapters/eghil-storage-*`, `adapters/eghil-cache-*` (manifests only today); tenant-prefix proof; transaction tenant key.
- **Acceptance:** real backends; cross-tenant leakage tests green.

### DP-DATA-S5 — Search / export / realtime / buffer / pipeline
- **Anchors:** `eghil-search/src/lib.rs:20,114,127 InMemorySearchEngine`; `eghil-export/src/*` (`managed.rs:32` ManagedExporter missing impl); `eghil-realtime/src/lib.rs:48,69,132,441` single-node; `eghil-buffer/src/wal.rs:74 Wal` disk WAL; `eghil-pipeline/src/processors.rs:294 Dedupe`.
- **Tasks:** pgvector backend (CAP-01); multi-node realtime bus; export tenant isolation; durable dedupe window; WAL replication decision.
- **Acceptance:** real backends; tenant keys; isolation proofs.

---

## 2. Deep task register (DP-DATA-S1 … DP-DATA-S6)

| Task | Scope | Exit evidence | Gate |
|---|---|---|---|
| DP-DATA-S1 | Outbox/inbox/fence/idempotency | crash matrix, restart dedupe | G5 |
| DP-DATA-S2 | Jobs fencing/cluster lock | cluster claim test | G5 |
| DP-DATA-S3 | Scheduler lock/durable | single-instance test | G5 |
| DP-DATA-S4 | Storage/cache/transaction adapters | cross-tenant suite | G5 |
| DP-DATA-S5 | Search backend + isolation | CAP-01 tasks S6.5 + DP-DATA-S5 | G5 |
| DP-DATA-S6 | Export/realtime/buffer/pipeline isolation | tenant-key tests | G5 |

---

## 3. Exit criteria (R6 / G5)

- Outbox: fenced lease + durable inbox + durable idempotency; restart-safe.
- Jobs: cluster-safe fencing/lock; durable stores.
- Scheduler: cluster lock.
- Storage/cache/export: real backends + tenant isolation.
- Search: real backend (CAP-01).

**End of deep data plan.**
