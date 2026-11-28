# KF13.01–KF13.07 full implementation candidate

**Snapshot:** 2026-11-24  
**Release state:** `IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`  
**Evidence class:** source/static + Python repository gates; native Rust and live database runtime `NOT_RUN`

## Executive disposition

This increment closes the source-level architecture gaps identified in KF13.01–KF13.07: database-backed recovery commit adapters, durable ordered inbox sequencing, business-producer intent publication, persistent schedule definitions/occurrences, workflow version/checkpoint restart tests, saga recovery host composition, supervised worker loops, and the missing `crates/build` workspace package.

It is not a production acceptance. `cargo`, `rustc` and `rustfmt` are unavailable in the execution environment. No live PostgreSQL/MySQL endpoints were provided. Accordingly, SQL transactionality, migration execution, multi-process fencing, native compilation, Rust tests, Clippy and doc tests remain `NOT_RUN` rather than inferred from source inspection.

## KF13.01 — workflow recovery commit stores and KF06 boundary

Implemented:

- PostgreSQL and MySQL `WorkflowRecoveryOperationCommitStore` adapters.
- Shared stable command digest and typed mutation preparation in `crates/adapters/src/database/recovery_commit.rs`.
- Consistent lock order: workflow instance → approved recovery action → execution projection → execution fencing authority → distinct resource fencing authority → attempt/checkpoint rows.
- In one SQL transaction: revalidate quorum/expiry/state/version/generation/claim, apply projection and attempt/checkpoint changes, append workflow event, insert KF04 outbox intent, append hash-chained recovery audit, terminalize execution and attempt history, release fences, and persist an idempotent commit receipt.
- Receipt read-back through `get_receipt` and principal/worker/scope-bound `reconcile_commit_receipt`, so a lost commit acknowledgement is resolved without re-running an external operation.
- Reversible PostgreSQL/MySQL receipt migration, manifest and SQLx mirrors.
- Worker host registration of governance, execution, source and commit storage ports for application modules.

Still open: native/live driver qualification; production recovery authorizer, worker authenticator, provider replay gateway, quarantine verifier and exact operation handler bindings; heartbeat/cancellation supervision during active provider work; business-domain resource adapters beyond the workflow recovery resource identities.

## KF13.02 — durable inbox and ordered aggregate sequencing

Implemented in both SQL adapters:

- Per-consumer, tenant-qualified aggregate cursor records.
- Cursor lock, deduplication, handler effects and cursor advancement share the inbox transaction.
- Event digest binds aggregate type, aggregate ID, sequence and payload bytes; altered ordering metadata under a reused event UUID is a conflicting duplicate.
- Gaps and stale sequence numbers fail closed; transaction rollback retains cursor/inbox consistency.
- Business notification producer migrated to the canonical `jobs.intent_publisher`; tenant and correlation/causation metadata are retained.

Still open: live concurrent delivery/replay tests and migration of every remaining domain producer that creates asynchronous jobs/events. The outbox-to-job-store boundary remains at-least-once with stable UUID reconciliation, not a distributed atomic commit.

## KF13.03 — job-state-machine runtime qualification

Added environment-gated PostgreSQL/MySQL regression tests for claim, heartbeat, lease expiry/reclaim, claim-generation fencing, attempt exhaustion, hard deadlines and terminal completion/dead-letter state.

Still open: execute the native tests; expand the live matrix for cancellation and worker kill, defer, retry/backoff, poison payloads, concurrent claims, crash recovery and database failover. These cases are not marked as run.

## KF13.04 — persistent scheduler

Implemented:

- PostgreSQL/MySQL durable schedule definition revisions and immutable definition digest.
- Unique occurrence identity derived from schedule/version/scheduled time, plus stable deterministic job UUID.
- Database-time due selection, row locks, claim tokens, lease expiry and monotonically increasing occurrence fencing epochs.
- Explicit bounded `Skip`, coalesced `FireOnce`, and bounded `CatchUp` misfire behavior.
- Production worker selects the durable store for the configured SQL driver and sends scheduled jobs only through the canonical KF04 intent publisher. A lost publisher acknowledgement reuses the same occurrence-derived job UUID; stale scheduler claims cannot acknowledge a newer claim.
- Degraded no-database mode is explicit and is not represented as durable scheduling.

The schedule registry is now thread-safe behind the shared `Arc`; modules can register new definitions or replace a same-key definition after boot through `jobs.schedule_registry`. The persistent scheduler reconciles a current catalog snapshot into the driver store before each claim pass; a changed definition digest creates an immutable database revision. Disabling a schedule is represented by replacing its definition with `enabled=false`, not deleting history.

Still open: explicit application-owned timezone/DST policy qualification; live two-process leader/claim/fence and crash/replay tests. Modules must actually obtain the registry and bind their schedule definitions—the platform does not synthesize business schedules. Occurrence acknowledgement and outbox publication are two commits; deterministic job identity and read-back make the handoff replayable, not cross-store atomic.

## KF13.05 — workflow version pinning and durable checkpoints

Existing immutable definition registries, pinned instance references and transactional checkpoint storage were retained. Added an environment-gated restart integration test for both SQL drivers: register immutable V1, reject altered V1, register V2, pin an instance to V1, advance through legal lifecycle states, commit a step checkpoint and terminal transition, reconstruct the adapter, and verify the instance still pins V1 and the checkpoint is durable.

Still open: execute tests on both databases; mixed-version fleet rollout, handler mismatch, checkpoint schema compatibility, malformed/tampered snapshot and failover qualification.

## KF13.06 — saga compensation ledger and recovery

Existing reverse-order compensation ledger, immutable workflow version pinning and compensation runner were integrated into the worker host. Both database drivers expose scoped `list_compensating_work`; the host supervises discovery and runner execution, skips execution while the immutable handler registry has no required bindings, and retains durable ledger state on handler errors/indeterminate outcomes. The worker host exposes the handler registry and runner to application modules.

Still open: application must bind exact operation-specific compensation handlers; live resource-specific KF05 fencing must be enforced by domain handlers; saga finalization and compensation crash/reconciliation behavior must be qualified against both drivers.

## KF13.07 — supervised worker lifecycle and crash recovery

The worker host applies restart supervision with capped exponential backoff to scheduler, outbox pump, local job-intent handoff, workflow wake-up re-pump, workflow dispatcher and saga compensation loops. Unexpected normal return, panic or cancellation is observed at a child task boundary and causes restart unless shutdown has begun. Supervisor backoff observes shutdown at bounded intervals. Existing worker/dispatcher/compensation drain operations use bounded joins, with timeout paths logged while durable attempts/ledgers remain authoritative.

Still open: production readiness/liveness integration, supervisor-level per-loop metrics/health exposure, active recovery-executor heartbeat and provider cancellation, process-kill/partition/failover tests, and load/SLO qualification. Restart supervision does not make external side effects exactly-once.

## Workspace build package

Restored `crates/build` with semantic change classification, topology validation and build planning APIs required by workspace consumers. The process-trace API explicitly reports unsupported/not-run until a real qualified OS observer such as ETW/eBPF is installed. It does not claim measured zero-build behavior without evidence.

## Validation evidence and limitations

Current run results are recorded in `conformance/kf13/acceptance-contract.json` and `conformance/kf13/test-evidence.json`. Static source checks and Python tests may pass; they do not prove Rust type correctness or database behavior. Required but unavailable validations:

- Rust 1.92 toolchain: `cargo fmt --check`, `cargo metadata`, `cargo check --workspace`, tests, Clippy and doc tests.
- PostgreSQL and MySQL migration-up/down execution and all adapter integration tests.
- Multi-process race, lease expiry, fencing, kill/restart, network partition and failover chaos tests.
- Performance/load/SLO and security review.
- KF10 and KF11 predecessor acceptance.

**Final status:** source implementation candidate. Do not label KF13 production-ready or accepted until those gates pass and release ownership approves the evidence.
