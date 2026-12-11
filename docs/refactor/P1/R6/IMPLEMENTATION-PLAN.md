# EGHIL — PHASE R6 IMPLEMENTATION PLAN — DURABLE EXECUTION

**Document class:** Phase implementation plan (planned)
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** PLANNED — execution pending (Phase R0 completed, final W0 exit-gate sign-off pending)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Scope and mandate

Phase R6 executes **V8-06 / Wave W6 / EPIC K6** of the MNC-grade refactor: durable execution contracts, outbox relay, inbox consumer, idempotency, job fencing.

---

## 1. Source anchors

- V9 Production Engineering Spec — §7 durable execution (Tab 1 L465-601), §4 simulation/determinism
- V8-06 phase mapping
- RF traceability: RF14 (persistence/transactions/events), RF17 (schema compatibility).

---

## 2. Sub-phase task breakdown (S6.1-S6.4)

| Sub-phase | Task | Description | Acceptance criterion | Exit artefact |
|---|---|---|---|---|
| S6.1 | Durable tables/contracts | **Verified 2026-12-02:** outbox (`platform_outbox`, `20261121000001_kf04_durable_outbox.sql:3`), inbox (`platform_inbox`, `20261121000002:3`), aggregate cursor (`20261124000001_kf13_ordered_inbox.sql:4`), idempotency (`foundation.sql:145` + `20261123000001_kf11:3-32`), job queue (`20260820000002_services.sql:8` + claim gen `20261120000001:3`) exist; **`external_call` ledger is ABSENT** — design-only. Create the `external_call` migration + type + reconcile semantics; contracts in `platform-services\src\events\outbox.rs:53,133` and `eghil-jobs\src\lib.rs:100,622` | Schema contracts defined; external_call created | Durable contract register |
| S6.2 | Outbox relay | **Verified 2026-12-02: no `TenantTx` type.** Atomic write path is `TenantGuardedPool::with_verified_tenant/with_tenant` (`adapters\...\postgres\mod.rs:461,488`) or `PgUnit` (`tx.rs:57,110`); relay is `RelayWorker::pump_once` (`platform-services\src\events\worker.rs:51,95`) + `OutboxStorage::claim_batch/renew_lease_fenced/mark_published_fenced` (`events\outbox.rs:155,224,238`; SQL `outbox_storage.rs:490,789,834`); partition by `hash(aggregate_id) % P` with fenced lease; publish then `published_at` update with lease epoch check; crash -> republish absorbed by inbox | Atomicity + lease epoch semantics | Relay qualification record |
| S6.3 | Inbox consumer | `ON CONFLICT DO NOTHING` insert; cursor compare (equal->apply, lower->dup, higher->park); broker ack after commit | Inbox semantics | Inbox qualification record |
| S6.4 | Idempotency / job fencing | Idempotency ledger semantics; job claim/complete fencing (`lease_epoch` check in completing write; 0 rows -> rollback); sweeper backoff/dead; external call unknown -> reconcile | §7.7 invariants | Durable execution qualification |

---

## 3. Module-wise work package mapping

- WP-ADT-02 (PG durable outbox/inbox/idempotency/jobs); WP-RUNTIME-06 (worker/lease/durable).

---

## 4. Features delivered

- Durable execution capability pack.

---

## 5. Enterprise double-checks

- **W6 exit**; **G5** data; data owner; real-provider tests (PG/MySQL separate).

---

## 6. Exit gate and evidence

- **Exit gate:** W6 exit; G5.
- **Evidence prerequisites:** §7.7 invariants in simulation and on real PostgreSQL.

---

## 7. Risks and open prerequisites

- Real-PostgreSQL evidence requires DB availability (currently `NOT_RUN`).

---

## 8. Capability completion task (binding)

### S6.5 Search backend conformance (CAP-01)
- **Actions:** `platform/eghil-search` is in-memory only; add a pluggable tenant-filtered backend (pgvector/OpenSearch), hybrid query path, and isolation tests.
- **Acceptance:** tenant filter cannot be bypassed; hybrid query conformance; backend swap without API change.

---

## 9. Platform data execution (binding)

- **Detail:** [`PLATFORM-ALL-TO-ALL-MASTER-PLAN.md`](../PLATFORM-ALL-TO-ALL-MASTER-PLAN.md) — P2-36..P2-45.
- **Tasks:** tenant-aware transaction (P2-36), storage/cache production adapters (P2-37/38), outbox fence + inbox type (P2-39), distributed job unique lock (P2-40), durable scheduler lock (P2-41), durable pipeline dedupe (P2-42), WAL replication decision (P2-43), data-plane CAS proof (P2-44), agents budgets/transport (P2-45).
- **Exit additions:** no unfenced outbox claim; cluster-safe locks.

---

## 11. Data architecture all-to-all (binding)

- **Detail:** [`DATA-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`](../DATA-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md); deep [`DEEP-DATA-ARCHITECTURE.md`](../DEEP-DATA-ARCHITECTURE.md); see also `DEEP-PLATFORM-DATA.md`.
- **Tasks:** DA-01..DA-22; deep DD-S1..DD-S12. **Exit additions:** `eghil_*` KF10 + fencing + tenant; D-53; KF04/05/06/23; `SnapshotCell`; real PG/MySQL adapters; migration pairs; no `eghil-*` DB naming.

---

**End of Phase R6 implementation plan.**
