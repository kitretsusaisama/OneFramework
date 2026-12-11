# KF-03 — Durable Job Lease Renewal and Heartbeat

**Document scope:** CONT-01 storage foundation; see current phase status below  
**Release state:** NOT ACCEPTED  
**KF-02 dependency:** KF-02 remains BLOCKED; KF-03 source work does not waive that gate.

## 1. Problem statement

The previous queue contract treated a worker claim as live for a fixed 900-second interval derived from `claimed_at`. Long-running work could not extend that interval, while a crashed worker could leave a row in `running` until the same fixed interval elapsed. A heartbeat must not be an owner-only update: it must prove that the exact claim generation is still live and owned by the same worker.

KF-03 makes the lease expiry explicit persisted state and introduces fenced renewal operations. The lease is separate from the job's hard deadline and retry counter.

## 2. Contract

A renewal is identified by:

`(job_id, tenant_scope, claim_generation, owner)`

The store accepts a renewal only when all of the following are true at the authoritative store clock:

- the row is `running`;
- the claim generation is the current generation;
- the owner matches the claimed worker;
- the current lease exists and has not expired;
- the hard job deadline is still in the future;
- the requested duration is between 1 and `MAX_CLAIM_LEASE_SECS` (currently 900 seconds).

The new expiry is capped at the job's hard deadline. A heartbeat cannot resurrect an expired claim, extend the hard deadline, change the retry attempt, or alter the monotonic claim generation. Tenant renewal also predicates on `tenant_id`; a cross-tenant job ID must remain indistinguishable from a missing job.

## 3. Source changes in CONT-01

| File/surface | Change |
|---|---|
| `platform/eghil-jobs/src/lib.rs` | Added optional `DurableJob.lease_expires_at`, a 900-second maximum duration, fail-closed platform and tenant renewal ports, in-memory renewal implementations, and regression tests. |
| PostgreSQL job store | Decodes and persists `lease_expires_at`; sets expiry on claim/reclaim; renews only the live generation and owner; clears expiry on terminal/defer/requeue/deadline transitions. Lease decisions use `clock_timestamp()` rather than transaction-start `now()`. |
| MySQL job store | Decodes and persists `lease_expires_at`; uses `UTC_TIMESTAMP(6)` for claim and renewal decisions; predicates renewal on tenant, generation, owner, running state, live lease and hard deadline. |
| Database migrations | Added PostgreSQL and MySQL forward migrations and a reversible PostgreSQL pair. Existing running claims are backfilled from the former 900-second `claimed_at` lease. Invalid running rows with missing ownership metadata are terminalized before the state constraint is added. |
| `engine_adapter.rs` and `claim_broker.rs` | CONT-01 initially bound the full claimed job snapshot. CONT-03 supersedes that binding with versioned immutable claim identity that excludes only renewable `lease_expires_at`; the live lease is checked and renewed against the authoritative store at execution boundaries. |
| `tooling/eghil-testkit`, examples and parity tests | Added `lease_expires_at: None` to enqueue/test fixtures and updated claimed-job fixtures to include an expiry. |

## 4. CONT-03 supersession and remaining constraints

The original CONT-01 storage API did not refresh the initial signed execution context. CONT-03 now implements broker-issued re-attestation for the same immutable application claim and a live lease guard checked at backend entry and immediately before backend commit. The context deadline is not mutated. The versioned binding excludes only the renewable `lease_expires_at`; job identity, tenant, execution identity, payload, retry/attempt state, owner, generation and hard deadline remain covered by the binding.

This does not establish full safety by itself. Rust tests have not been executed, and the final fence currently uses a separate job-store operation/connection from the business transaction. A privileged revoke/defer can therefore race after the final check and before COMMIT. CONT-04 requires same-transaction row fencing or a documented, enforceable constrained-revocation protocol.

There is also a functional duration mismatch: the default System profile deadline is 60 seconds while `JobDef` defaults to 300 seconds. Re-attestation cannot extend beyond the immutable context deadline. Until a dedicated bounded job profile or checkpoint model is implemented and qualified, do not claim that default jobs can run for their full configured 300 seconds.

## 5. Migration and compatibility

`DurableJob.lease_expires_at` defaults to `None` during Serde deserialization for compatibility, but a live `running` job without a persisted expiry is not considered valid by the broker or renewal operations.

The PostgreSQL migration backfills existing running jobs to `LEAST(claimed_at + 900 seconds, deadline)`. Its down migration requires workers to be drained and drops renewal state; after independently renewed leases exist, rollback is operationally disruptive and must be treated as a controlled downgrade, not a routine reversible action.

The MySQL migration adds `DATETIME(6)`, backfills the previous 900-second expiry, and adds a CHECK constraint. The supported MySQL minimum version must be pinned and verified because CHECK enforcement differs among MySQL 8 releases. The current broad adapter label is not enough evidence.

## 6. Test plan and acceptance gates

### Implemented in source, not yet executed natively

- In-memory platform renewal with live fence, duration bounds and hard-deadline cap.
- Rejection of invalid duration, wrong owner, stale generation and expired lease.
- Tenant-scoped renewal and cross-tenant invisibility.

### Required before CONT-01 acceptance

- Cargo compile, test, Clippy and rustfmt in the canonical workspace after the missing `crates/build` package is restored.
- PostgreSQL and MySQL migration tests on clean and upgraded fixtures.
- Database integration tests for platform and tenant renewal and SQL affected-row behavior.
- Race matrix: renew vs reclaim, complete, fail, defer, kill and deadline sweep.
- Multi-process tests proving only one generation is live and no stale generation can renew.

### Required before KF-03 release

- Structured worker heartbeat lifecycle with bounded cadence, jitter, cancellation and shutdown semantics.
- Lease-aware execution authority refresh/checking, keeping broker-only signing and hard-deadline enforcement.
- Observability, operational runbook, rollout and rollback evidence.

## 7. Current verification status

This increment is a source-level start, not a production validation claim. The current execution environment has no `cargo`, `rustc` or `rustfmt`. PostgreSQL and MySQL services are not available for integration verification. See `BACKLOG.md` for the complete phase and acceptance ledger.
