# KF06 CONT-04-01 qualification record

**Status:** `SOURCE_CONFORMANCE_ONLY`  
**Source guard:** 43/43 passed  
**Repository Python suite:** 83 passed  
**Native Rust:** not run (cargo/rustc/rustfmt unavailable)  
**PostgreSQL/MySQL:** not run (no configured live endpoints)  
**Multi-process/chaos:** not run

## Implemented source paths

- Bounded dispatcher admission and graceful drain.
- Marker-enforced database-authoritative workflow lease store.
- Database lease heartbeat and handler lease-loss signal.
- Per-step manifest deadline.
- Immutable handler mapping by exact definition reference and step ID.
- Stable effect identity and deterministic UUIDv5 attempt identity.
- Durable `Intent -> Running` transition with `workflow.step.started` event in one SQL transaction for PostgreSQL and MySQL.
- Outcome commit requires durable `Running` state and is fenced by the current workflow lease.
- Deterministic bounded retry delay; delay is added using database time by the persistence adapters.
- Timeout/abandoned `Running` becomes `Indeterminate` and quarantined.
- KF04 transactional outbox wake-up rows remain in the existing event relay path.
- Free-form handler error text is hashed rather than stored in workflow event payloads.
- Handler and heartbeat Tokio tasks are abort-on-drop; panics/cancellations become indeterminate, and persisted manifests are revalidated before execution.
- A lease-release failure after a committed outcome is logged without converting the committed result into a retryable dispatch failure.

## Source conformance

Run:

```bash
python scripts/kf06_cont04_guard.py --output conformance/evidence/kf06-cont04-01-source.json
python -m pytest -q scripts/tests
```

The guard verifies source structure and authored behavior contracts. It does not compile Rust or execute SQL.

## Explicitly unqualified / not implemented

1. KF03 durable job queue claim generation is not yet connected to dispatcher invocation. `PgJobStore` and `MySqlJobStore` are existing durable stores, but this bridge is still open.
2. KF04 inbox-to-job handoff and pending wake-up re-pump are open. A side-effecting handler must never run inside the inbox transaction.
3. No native Rust build or Tokio tests ran.
4. No PostgreSQL/MySQL migration or adapter integration tests ran.
5. No process-kill, network partition, DB failover, stale-worker or broker-ack-loss chaos tests ran.
6. The first scheduler executes one step at a time per workflow instance; `max_parallel_steps` is not yet exploited.
7. Global workflow `max_runtime_ms` enforcement is not yet wired to an authoritative database-clock deadline.

## Release decision

`NOT_ACCEPTED_BLOCKED`. This increment may be used for further development and native qualification, but not represented as a production-ready workflow dispatcher.
