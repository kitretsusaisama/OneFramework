# EGHIL — PHASE R6 DEEP IMPLEMENTATION PLAN — DURABLE EXECUTION

**Document class:** Deep implementation plan
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** COMPLETED (deep layer authored) — execution pending phase exit
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Source tasks under deep coverage

S6.1 (durable tables/contracts), S6.2 (outbox relay), S6.3 (inbox consumer), S6.4 (idempotency/job fencing).

## 1. Deep tasks

### Deep S6.1-01 — Durable contract fn-level
- Outbox (tenant/event/aggregate_seq/PK, partition by range), inbox, aggregate cursor, idempotency ledger, job queue, external_call ledger: fn-level store contracts + migrations.

### Deep S6.2-01 — Outbox relay fn-level
- Business write + outbox insert atomic in `TenantTx`; relay partition `hash(aggregate_id) % P`; fenced lease; publish then `published_at` update with lease epoch check; crash -> republish absorbed by inbox.

### Deep S6.3-01 — Inbox consumer fn-level
- `ON CONFLICT DO NOTHING`; cursor compare (equal -> apply, lower -> dup, higher -> park); broker ack after commit.

### Deep S6.4-01 — Idempotency / job fencing fn-level
- Idempotency ledger semantics; job claim/complete fencing (`lease_epoch` check in completing write; 0 rows -> rollback); sweeper backoff/dead; external call unknown -> reconcile.

## 2. Missing items audit (R6)

- **None flagged** at deep layer authoring; S6.1-S6.4 deep coverage complete.

## 3. Exit linkage

- Deep exit -> phase exit (W6, G5).

---

## 4. Verified code anchors (2026-12-02)

Full register: [`CODE-ANCHORS-AND-CORRECTIONS.md`](../CODE-ANCHORS-AND-CORRECTIONS.md).

- Outbox: `platform-services\src\events\outbox.rs:53 OutboxRecord`, `:133 OutboxStorage`, `:155 claim_batch`, `:224 renew_lease_fenced`, `:238 mark_published_fenced`; relay `events\worker.rs:51 RelayWorker`, `:95 pump_once`, `:212 process_record`; SQL `adapters\...\postgres\outbox_storage.rs:490,789,834,959`.
- Inbox: `events\inbox.rs:62 DurableConsumerInbox`, `:78 execute_verified`; SQL `inbox_storage.rs:33,161`.
- Jobs: `eghil-jobs\src\lib.rs:100 DurableJob` (`claim_generation` 114, `lease_expires_at` 133), `:622 JobStore`, `:725 TenantJobStore`; `claim_broker.rs:309 LeaseExecutionFence`, `:440 JobClaimBroker`; SQL `jobstore.rs:132,174,186 (SKIP LOCKED),285`.
- Scheduler: `eghil-scheduler\src\durable.rs:92,94`; SQL `scheduler_store.rs:159` (fence 245-268).
- Tables: `20261121000001:3`, `20261121000002:3`, `20261124000001:4`, `foundation.sql:145`, `20261123000001:3-32`, `20260820000002:8`, `20261120000001:3`, `20261124000003:2,23`.
- **`external_call` ledger absent** — must be created in S6.1.

---

**End of Phase R6 deep implementation plan.**
