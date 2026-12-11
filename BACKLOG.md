# EGHIL Engineering Backlog

> Repository state captured after KF-06 CONT-05-03-01 approval operations source candidate. This is the execution backlog, not an acceptance certificate. A source change marked complete below is still subject to native compilation, database integration, concurrency qualification and operational validation.

## Phase status

| Phase | State | Gate |
|---|---|---|
| KF-02 — Canonical Kernel, Foundation, Types and Error Contracts | **BLOCKED** | Do not mark accepted; the workspace still references the missing `crates/build` package and native validation is unavailable. |
| KF-03 — Durable Job Lease Renewal and Heartbeat | **IN PROGRESS** | CONT-01 storage, CONT-02 heartbeat orchestration and CONT-03 broker re-attestation/live backend-fence source paths are implemented. CONT-04 qualification harness and CONT-05 operational contract/runbook are started; database atomicity, full-duration job deadlines, native compilation and production wiring remain open. |
| KF-04 — Transactional Outbox Relay and Inbox Correctness | **IN PROGRESS** | CONT-02 through CONT-05 source implementations and canonical outbox wiring are present. Native compilation, live DB/broker qualification, operational inbox retention/replay, performance/chaos evidence and release approval remain open. KF-03 acceptance is not implied. |
| KF-05 — Distributed Coordination and Fenced Locks | **IN PROGRESS** | CONT-01 audit and source hardening started. Canonical durable fencing authority, resource-side fence checks, job/scheduler integration, leader election, cancellation-safe singleflight and live Redis/chaos qualification remain open. |
| KF-06 — Durable Workflow Runtime and Saga Orchestration | **IN PROGRESS — NOT ACCEPTED** | Source candidates exist through CONT-05-04-02-02-01. The exact archive still references missing `crates/build`; native Rust and live PostgreSQL/MySQL gates are unrun; recovery atomic commit adapters and several host-supervised loops are not implemented; CONT-06 and KF06-FINAL remain open. See `docs/engineering/KF06_END_TO_END_CLOSURE_PLAN.md` and `conformance/kf06/closure-audit.json`. |
| KF-08 — Persistence, PostgreSQL/MySQL dialects, migrations, query engine and ORM | **IN PROGRESS — NOT ACCEPTED** | Manifest-driven migration selection/order, adapter transaction sessions, tenant-scoped raw-query limits and safer MySQL upsert behavior have source repairs. Rust/native, live database, complete online DDL, general ORM unit-of-work, query deadlines and operational qualification remain open. See `docs/engineering/KF08_REPAIR_AND_CLOSURE_2026-11-22.md`. |
| KF-10 — Tenant authority, isolation and lifecycle | **IN PROGRESS — NOT ACCEPTED** | KF10.10 adds host-owned Ed25519 execution-context attestation, a dedicated PostgreSQL primary replay pool, final principal/membership revalidation inside DispatchBus, and verified handler dispatch. Worker ingress and resource adoption remain incomplete; native Rust and live DB qualification remain open. |
| KF-15 — Release trust, installation and channel governance | **SOURCE IMPLEMENTATION CANDIDATE — NOT ACCEPTED** | Manifest/provenance/SBOM/trust-root/TUF/transactional installer/uninstall/channel governance source paths and strict signed-install verification are present. Latest continuation hardens complete SLSA subject validation, contiguous channel sequences and canonical lowercase digests. Native Rust, KMS/HSM, scanner execution, privileged OS install/uninstall, cross-platform crash recovery and WORM evidence backends remain unqualified. See `docs/engineering/KF15_RELEASE_TRUST_INSTALLATION_IMPLEMENTATION.md`. |

KF-03 source work may proceed while KF-02 is blocked, but it does not waive, close or imply acceptance of any KF-02 gate. The runtime/production release gate remains dependent on KF-02 closure.

---

## KF-02 — Remaining acceptance backlog

### KF02-B01 — Restore workspace completeness

- [ ] Restore the intended `crates/build` package and its `Cargo.toml`, source, tests and workspace metadata.
- [ ] Reconcile all workspace members and `xtask` references; do not create an empty placeholder crate just to make metadata resolve.
- [ ] Run `cargo metadata --locked --all-features` and retain the JSON evidence.
- [ ] Run formatting, Clippy and full test matrices on the supported native targets and WASM targets.

**Acceptance:** clean locked dependency resolution; every declared workspace member exists; no temporary manifest exclusions or stub packages; CI evidence is retained.

### KF02-B02 — Production worker trust bootstrap

- [ ] Implement a production `WorkerAuthenticator` backed by the approved machine identity or credential system.
- [ ] Bind worker identity, queue/tenant authorization, credential expiry, revocation and rotation to a trusted source. A worker name or request header is not identity proof.
- [ ] Provision the context-signing key through the approved secret/KMS mechanism; define key IDs, rotation overlap, revocation and disaster recovery.
- [ ] Configure a cluster-wide replay/nonce store and define its availability and fail-closed behavior.
- [ ] Wire the example/production worker host to `JobClaimBroker`; remove placeholder startup paths and test both authorized and denied startup.
- [ ] Migrate the successful worker-dispatch and parity tests to broker-issued claims and run them with Cargo.

**Acceptance:** no worker can claim or execute using a self-declared identity; no host path can sign arbitrary job snapshots; key rotation and replay behavior are exercised across independent processes.

### KF02-B03 — Durable-store evidence

- [ ] Run PostgreSQL migrations against a clean database and an upgrade database containing pending, running, expired and malformed legacy jobs.
- [ ] Run the equivalent MySQL migration and upgrade matrix.
- [ ] Verify RLS/tenant isolation, platform-only queue access, fenced completion/failure/defer/kill, and cross-tenant non-disclosure.
- [ ] Run lock contention, duplicate claim, stale worker, process crash and retry-budget exhaustion tests.
- [ ] Verify migration rollback only after worker drain and document data/lease semantics.

**Acceptance:** database-backed tests pass on supported server versions; no stale generation can renew or mutate a reclaimed job; a cross-tenant ID is indistinguishable from a missing ID.

### KF02-B04 — Close and certify

- [ ] Run the full contract guard and reconcile every BLOCKER/WARNING against an owner and evidence artifact.
- [ ] Run Rust unit, integration, doc, Clippy and formatting checks in the canonical CI environment.
- [ ] Run security review of broker authority, tenant/platform queue separation, context attestation, replay storage and error redaction.
- [ ] Publish an immutable KF-02 acceptance report with toolchain versions, database versions, test counts, failure logs and artifact hashes.

**Exit rule:** KF-02 is accepted only when every mandatory gate is PASS. A Python source guard, generated archive or successful static scan is not a substitute for Rust/database evidence.

---

## KF-03 — Durable Job Lease Renewal and Heartbeat

### Objective

Replace the fixed claim-age assumption with a bounded, persisted, renewable lease. A lease renewal is a fenced mutation, not an owner-only keepalive. The store's clock is authoritative for durable adapters. The job's hard deadline and retry budget remain independent and cannot be extended by a heartbeat.

### Invariants

1. A renewable claim is identified by `(job_id, tenant_scope, claim_generation, owner)` and must still be `running`.
2. A renewal is accepted only while the current lease is live and the hard job deadline has not elapsed. Expired claims are never revived.
3. The requested lease is `1..=MAX_CLAIM_LEASE_SECS` (currently 900 seconds) and the resulting expiry is capped at the hard job deadline.
4. Claim generation is monotonic. Renewal does not increment or refund the retry attempt, and defer never refunds the generation.
5. A terminal transition, defer, requeue, deadline sweep or reclaim clears the previous lease expiry.
6. Platform and tenant operations have separate authorization boundaries. Tenant renewals must carry tenant scope in the store query.
7. PostgreSQL/MySQL time comes from the database, not a worker-provided timestamp. In-memory behavior is a test/degraded mode, not a distributed lease authority.
8. A worker that loses renewal must stop protected work and must not report successful completion. Fencing every durable side effect remains mandatory; cancellation alone is not a fencing mechanism.
9. Heartbeat traffic must be bounded, jittered and observable. It must not create an unbounded write-amplification loop or keep a dead worker's claim alive.
10. A renewed durable lease must remain consistent with execution authority. CONT-03 now adds broker re-attestation and a live backend fence; however, the immutable System context deadline is 60 seconds while the default job timeout is 300 seconds, and final revocation-to-COMMIT atomicity is not yet proven.

### CONT-01 — Persisted lease foundation (source started)

- [x] Add `DurableJob.lease_expires_at` with backwards-compatible Serde default.
- [x] Reject enqueue payloads that attempt to pre-seed ownership or a lease.
- [x] Add a bounded lease duration constant and fail-closed default renewal methods to `JobStore` and `TenantJobStore`.
- [x] Implement fenced in-memory platform and tenant renewal.
- [x] Persist and decode expiry in PostgreSQL/MySQL job stores.
- [x] Make claim/reclaim set expiry and make expiry—not `claimed_at + TTL`—the source of lease liveness.
- [x] Make terminal/defer/requeue/deadline paths clear the expiry.
- [x] Add PostgreSQL and MySQL forward migrations plus a reversible PostgreSQL migration pair.
- [x] Use PostgreSQL `clock_timestamp()` and MySQL `UTC_TIMESTAMP(6)` in lease-critical decisions; avoid PostgreSQL transaction-start `now()` on lease paths.
- [x] Add in-memory platform/tenant renewal regression tests.
- [ ] Compile Rust and run the new Rust tests (toolchain is unavailable in the current execution environment).
- [ ] Apply migrations to actual PostgreSQL/MySQL servers and test upgrade/rollback behavior.

**CONT-01 status:** source implementation started; not a completed or accepted phase. It is not evidence of a functioning worker heartbeat.

### CONT-02 — Worker heartbeat orchestration

- [x] Add an explicit lease/heartbeat policy object with bounded lease, interval, deterministic jitter and safety-margin validation.
- [x] Add brokered-claim heartbeat execution using the exact `(job_id, generation, owner)` fence.
- [x] Run synchronous store renewal on Tokio blocking workers rather than blocking the async executor.
- [x] Fail closed on renewal error, unsafe returned expiry, heartbeat task failure or premature heartbeat termination; drop the handler execution future and return no success outcome.
- [x] Join heartbeat shutdown after handler completion so heartbeat errors are not silently discarded.
- [ ] Complete deterministic async lifecycle tests for handler completion, renewal success/loss, cancellation race, stalled blocking-store operations and heartbeat task cleanup. A limited delayed-handler renewal test is authored but has not been run.
- [x] Add an explicit lease/heartbeat policy object. Define renewal TTL, interval, jitter and safety margin; reject incoherent configuration. A bounded total-renewal cap remains an operational policy decision.
- [x] Start heartbeat before dispatching long-running handler work and keep it tied to the exact brokered claim fence.
- [x] Renew at a conservative fraction of the lease (default one-third of the TTL, with bounded deterministic jitter); tune from latency and outage evidence rather than treating this proposal as a universal constant.
- [x] Define fail-closed behavior for renewal error, heartbeat failure and handler cancellation; [ ] qualify DB outage, blocked-store timeout, graceful shutdown, process suspend/resume, lost network and hard-deadline approach.
- [x] On stale/failed renewal, drop the handler execution future and return no successful outcome. Durable side effects still require independent fencing; the old worker must not complete, fail, defer or acknowledge using a stale claim.
- [x] Make heartbeat task lifetime structured: it is signalled to stop and joined on handler exit; errors are not dropped.
- [ ] Define whether a transient database failure permits a small safety window, and prove that window cannot overlap a reclaim. Default is fail closed.
- [ ] Keep the heartbeat from extending the hard job deadline or retry budget.

**CONT-02 source status:** heartbeat policy and broker orchestration are implemented. Full acceptance remains open pending deterministic async lifecycle tests, renewal timeout/database outage behavior, native Rust compilation and live adapter tests.

**Acceptance:** deterministic tests cover handler shorter/longer than lease, renewal success, renewal loss, timeout, cancellation race, shutdown, deadline cap, and heartbeat task cleanup. A worker crash stops renewal and makes the job reclaimable after expiry.

### CONT-03 — Lease-aware execution authority

- [ ] Resolve the current mismatch: the signed `ExecutionContext` deadline is capped to the first claim's expiry, so extending the database lease alone does not extend execution authority.
- [x] Choose and document a combined design: broker re-attests a short-lived context for the same immutable claim, while a live lease guard is checked at backend entry and pre-commit. The context remains bounded by its immutable deadline; no in-place authority fields are extended.
- [x] Keep job-context issuance broker-only; the worker receives an encapsulated broker claim and cannot request the runner to sign an arbitrary claim. Production host authenticator/key/replay-store bootstrap remains open.
- [x] Bind refreshed attestations to immutable job/tenant/execution/payload/attempt/owner/generation/deadline identity, the same pinned context/runtime snapshot and the same issuer/key/audience; the mutable lease expiry is checked against the durable store.
- [ ] Prove stale contexts cannot commit after another worker reclaims the job. Authored Rust source tests cover a reclaim observed at the backend fence, but are unexecuted and do not close the separate-check-to-COMMIT race.
- [x] Specify that handler cancellation drops the execution future but cannot undo arbitrary CPU/network side effects; external effects require transactional outbox delivery and receiver idempotency/fencing. End-to-end enforcement remains open.

**Source status:** broker re-attestation, immutable binding, shared expiry refresh and backend entry/pre-commit fence paths are present. The Rust tests are authored but unexecuted. A functional 60-second System profile versus 300-second default-job timeout mismatch remains; the external check-to-COMMIT race also remains open.

**Acceptance:** adversarial tests prove that an old worker cannot commit after lease expiry/reclaim, including same-worker ABA, process pause/resume, and network partition. No execution context can outlive the current claim or hard deadline, and valid long-running jobs can run up to their configured hard deadline without holding an unsafe unbounded transaction.

### CONT-04 — Database and concurrency qualification

- [ ] PostgreSQL integration: concurrent renewal vs reclaim, renewal vs completion, renewal vs defer, row-lock wait, database failover and clock behavior.
- [ ] MySQL integration: same race matrix, transaction isolation, lock wait and affected-row semantics.
- [ ] Validate migration behavior on supported server versions. MySQL CHECK enforcement must be confirmed (minimum MySQL version must be explicitly pinned; do not assume all “MySQL 8” releases enforce CHECK constraints).
- [ ] Verify the composite/partial indexes against realistic queue cardinality using EXPLAIN and load tests.
- [ ] Test tenant-scoped renewal across tenants and with RLS/query-layer enforcement.
- [ ] Run property/state-machine tests over claim, renew, expire, reclaim, complete, fail, defer and kill transitions.
- [ ] Test `claim_generation` overflow, malformed legacy rows, hard-deadline expiry and exhausted retry budgets.

**Acceptance:** database-backed linearizability/race tests pass; only one generation is live at a time; no stale heartbeat can extend a reclaimed claim; query plans and lock contention meet declared SLOs.

### CONT-05 — Operations, telemetry and rollout

- [ ] Emit metrics for renewal attempts/success/failure, lease remaining at renewal, late heartbeat, stale fence, reclaim, expired running job, cancellation latency and database latency.
- [ ] Avoid job payloads, credentials, signing material, tenant identifiers or raw errors in metric labels/logs.
- [ ] Add dashboard and alerts for renewal failure rate, lease starvation, reclaim storms, long-running handlers and DB lock waits.
- [ ] Add bounded exponential retry with jitter only where it cannot cause lease expiry ambiguity; no retry after the current fence is stale.
- [ ] Define rollout ordering: schema first, workers with renew support second, enforcement/shorter leases last. Define mixed-version behavior.
- [ ] Document migration rollback prerequisites and whether rolling back after renewals is safe (currently the PostgreSQL down migration requires workers drained and loses individually renewed expiry data).
- [ ] Run production-like soak, load, failover and chaos tests before enabling by default.

**Acceptance:** operational owner, SLOs, dashboards, alerts, rollback and incident runbooks exist; canary and soak evidence are approved.

---

## CONT-04 and CONT-05 — Qualification and operations (started)

### CONT-04 — Qualification harness

- [x] Add `scripts/kf03_qualification.sh source` to run Python regression tests, assert the inherited KF-02 blocker set, and emit KF-02/KF-03 source reports.
- [x] Add the PostgreSQL/MySQL race matrix, migration verification requirements, property/state-machine invariants and evidence checklist in `docs/engineering/KF03_CONT04_QUALIFICATION.md`.
- [ ] Add real SQLx integration tests for renew/reclaim/complete/defer/kill races on PostgreSQL and MySQL.
- [ ] Prove the final-check-to-COMMIT revocation race is closed with a same-transaction claim-row lock/token, or approve and implement a constrained revocation protocol.
- [ ] Run clean-install/upgrade/rollback migration matrix and query-plan/load qualification on pinned database versions.

### CONT-05 — Operational readiness

- [x] Add the low-cardinality `JobLeaseObserver` contract and typed renewal/attestation lifecycle events.
- [x] Add metric naming, alert proposals, rollout ordering, incident response and rollback guidance in `docs/engineering/KF03_CONT05_OPERATIONS.md`.
- [ ] Implement and wire a bounded non-blocking production metrics/tracing adapter; the default remains a no-op observer.
- [ ] Add dashboards, alerts, worker-control-pool saturation telemetry and operational ownership.
- [ ] Complete key rotation/revocation, replay-store availability, canary, soak, failover and chaos evidence.

**CONT-04/05 status:** qualification and operating docs are started, not completed. No live PostgreSQL/MySQL race or production telemetry evidence is claimed.

---

## Current implementation constraints and known risks

- Rust toolchain validation has not been run in this environment. Do not infer compilation from text-level source checks.
- PostgreSQL/MySQL migrations and adapter SQL have not been exercised against live database servers.
- The example worker does not yet have a production authenticator/key/replay-store bootstrap; CONT-03D intentionally left that host fail-closed.
- The broker now exposes `execute_with_heartbeat` and refreshes short-lived attestation expiry for the same immutable context and claim. Production worker-host wiring and deterministic async lifecycle qualification remain open.
- The broker now refreshes short-lived attestation expiry only for the same immutable context and application claim, while a live durable fence is checked at backend entry and pre-commit. However, the current System context deadline is 60 seconds versus the default 300-second job timeout; multi-minute jobs are not yet supported by this context model.
- Final revocation-to-commit atomicity is not proven: the live job-store fence uses a separate operation/connection from the business transaction. A revoke/defer can race after the last fence check and before COMMIT.
- The MySQL CHECK constraint needs a pinned, verified minimum server version. The adapter registry currently uses a broad MySQL 8.0+ label.
- The workspace still lacks `crates/build`, an inherited blocker that prevents a trustworthy full-workspace validation run.

## Priority order

1. Restore KF-02 buildability and close its security/runtime test gates without stubbing.
2. Finish KF-03 CONT-01 validation in native CI and both database fabrics.
3. Implement CONT-02 heartbeat lifecycle and CONT-03 lease-aware execution authority as one coordinated change; do not ship only a timer.
4. Complete CONT-04 race/upgrade testing before CONT-05 rollout work.
5. Keep KF-03 release blocked until all mandatory CONT acceptance criteria pass.


## KF-04 — Transactional Outbox Relay and Inbox Correctness

### Objective

Deliver externally visible side effects with durable at-least-once semantics, explicit delivery certainty, lease-fenced relay ownership, deterministic aggregate ordering, and idempotent consumer processing. Do not claim exactly-once delivery: the broker/network and local database do not share a commit protocol. Correctness comes from durable intent, stable event identity, controlled retry/reconciliation, and receiver-side idempotency.

### Invariants

1. A relay mutation is authorized only by `(event_id, worker_id, lease_token)` while status is in the expected state and the lease expiry is strictly greater than the storage clock. Expiry is exclusive: `lease_expires_at <= now` is expired.
2. Publish acknowledgement, retry, dead-letter and indeterminate transitions must be fenced; none may succeed after lease expiry, even before a recovery worker runs.
3. Ambiguous publish outcome is `Indeterminate`, never a blind retry. Indeterminate records are excluded from normal delivery claiming and require an explicit reconciliation lease/probe.
4. Reconciliation is read-only against the external system and may resolve only to `Published`, `Retrying` or `DeadLetter` under a current reconciliation fence.
5. Aggregate stream order is deterministic. A later extant sequence must not overtake any earlier non-published sequence in the same tenant/aggregate stream. Dead-letter and indeterminate predecessors block later events until an explicit policy decision.
6. Batch enqueue is all-or-nothing. Validate duplicate `(tenant_id, idempotency_key)` pairs and record IDs across the entire batch before inserting any record.
7. Optional port capabilities fail closed. A default method must never return success while performing no storage mutation.
8. Database adapters must use database time and atomic SQL locking/conditional updates. Caller-supplied time is permitted only for in-memory deterministic tests.
9. Domain state and outbox intent must commit in the same durable database transaction in production. An in-memory coordinator or separately committed outbox batch is not a durable unit-of-work guarantee.
10. Consumer deduplication and consumer side effects must share a transaction or an equivalent idempotency protocol. A separate inbox insert and a separate business commit are not atomic.

### CONT-01 — Baseline audit and threat model

- [x] Inspect `platform-services/events/outbox.rs`, adapter in-memory outbox, relay worker, retry classifier, reconciliation path, and legacy SQL outbox adapters.
- [x] Identify lease-expiry finalization gaps, no-op success defaults, batch partial-write risk, nondeterministic HashMap claim order, duplicate-ID overwrite risk in adapter, and concrete-store coupling in reconciliation.
- [x] Identify that `PgOutboxStore` and `MySqlOutboxStore` currently implement the separate legacy `eghil_event::OutboxStore` API, not the new `platform_services::events::OutboxStorage` fence/batch contract.

**CONT-01 status:** source inventory and threat model completed; no production or database adapter acceptance implied.

### CONT-02 — Fenced in-memory storage contract and relay certainty

- [x] Enforce complete status/owner/token/expiry validation for platform-store published, retry, dead-letter and indeterminate transitions.
- [x] Make expiry exclusive (`expiry <= now` is expired) across platform and adapter in-memory stores.
- [x] Add caller time to dead-letter transitions so the in-memory contract can reject expired owners.
- [x] Add deterministic claim ordering and aggregate predecessor blocking in both in-memory stores.
- [x] Reject duplicate record UUIDs rather than overwriting an existing outbox row or corrupting the idempotency index.
- [x] Add all-or-nothing `enqueue_batch_atomic`; validate all keys and IDs before inserting any row.
- [x] Reject enqueue-time forged state: records must start Pending with zero attempts and no lease/publication metadata.
- [x] Require aggregate metadata to be complete and reject duplicate tenant/aggregate/event-sequence positions in single and batch enqueue paths.
- [x] Move `AtomicDomainContext` behind `Arc<dyn OutboxStorage>` and call only the atomic-batch port. Unimplemented batch capability returns `UnsupportedOperation` (fail closed).
- [x] Move `IndeterminateReconciler` to the `OutboxStorage` port; remove concrete in-memory dependency.
- [x] Add an explicit reconciliation-claim path for expired `Indeterminate` events without making them publishable or incrementing delivery attempt count.
- [x] Make indeterminate mark/reconcile operations mandatory trait methods; adapters cannot inherit a success no-op.
- [x] Add typed `PublishFailureKind` outcomes (`RetryableNotAccepted`, `PermanentNotAccepted`, `RateLimited`, `UnknownOutcome`); legacy publishers default conservatively to `UnknownOutcome`.
- [x] Route typed `UnknownOutcome` to `Indeterminate`, not regular retry/dead-letter; worker no longer infers delivery certainty from error strings.
- [x] Honor explicit publisher `retry_after_ms` for rate-limited, proven-not-accepted publish attempts.
- [x] Keep the retry helper from retrying the legacy `UnknownOutcome` kind.
- [x] Propagate retry, dead-letter, indeterminate and acknowledgement persistence errors instead of discarding them.
- [x] Add exact-expiry, stale-owner, stream-order, atomic-batch, duplicate-ID, indeterminate-reclaim and relay-timeout regression tests.
- [x] Add platform/adapter tests for preseeded dispatch state, aggregate sequence collision, and typed publish certainty; tests are authored but unexecuted.
- [ ] Run Rust compilation, formatting, unit/integration/doc tests and Clippy in native CI.

**CONT-02 source status:** in-memory source contract hardening implemented, including typed publisher certainty and enqueue validation; not Rust-compiled or runtime-qualified in this environment. CONT-03 now supplies source-level durable PostgreSQL/MySQL adapters and migrations, pending native compilation, live DB qualification and canonical execution-pipeline wiring.

### CONT-03 — Durable PostgreSQL/MySQL outbox adapter

- [x] Add separate `PgOutboxStorage` and `MySqlOutboxStorage` implementations for the new `platform_services::events::OutboxStorage` contract; leave legacy `eghil_event::OutboxStore` adapters separate.
- [x] Add caller-owned SQLx transaction append helpers so aggregate/domain writes and outbox rows share one transaction; use savepoints so a failed multi-row append cannot leak a committed prefix.
- [x] Add PostgreSQL `FOR UPDATE SKIP LOCKED` claiming and MySQL transaction/row-lock claiming; assign lease token, owner, database-clock expiry and attempt atomically.
- [x] Fence published/retry/dead-letter/indeterminate/reconcile transitions after row lock using status, owner, token and database-clock expiry.
- [x] Add a distinct Indeterminate reconciliation claim path; normal delivery claims exclude Indeterminate.
- [x] Add PostgreSQL reversible migrations and MySQL migrations, tenant-scoped idempotency and stream uniqueness, lease/aggregate checks, and claim/stream/tenant indexes.
- [x] Add explicit adapter access scope; PostgreSQL uses RLS as a second boundary; MySQL applies explicit tenant predicates because it has no native RLS.
- [x] Make expired delivery leases Indeterminate, not automatically retryable; propagate recovery persistence errors.
- [x] Add fenced lease renewal to in-memory, PostgreSQL and MySQL stores.
- [x] Persist broker routing topic and backfill existing rows from `event_type` without replacing the legacy outbox table.
- [x] Wire canonical `PostgresBackend` and `MySqlBackend` event writes to append through `platform_outbox` inside the same domain transaction; no dual-write to the legacy relay table.
- [x] Require the canonical backend to pass its authenticated tenant scope to caller-owned appends; PostgreSQL verifies the existing tenant GUC and MySQL verifies all records against the supplied scope.
- [x] Author environment-gated live tests for concurrent claim ownership, tenant isolation, scoped idempotency, stale completion, duplicate batches, transaction rollback and inbox behavior (not executed here).
- [ ] Run Rust compilation, formatting, Clippy, unit/integration/doc tests and full workspace regressions in native CI.
- [ ] Apply clean/upgrade/rollback migrations to actual PostgreSQL and MySQL servers and verify database role/grant behavior.
- [ ] Run live race, concurrent claim, stale completion, duplicate batch, rollback and tenant-isolation tests on both engines.
- [ ] Run high-cardinality `EXPLAIN` and lock-contention/throughput tests for aggregate stream-head predicates.

**CONT-03 source status:** implementation and canonical source wiring are present. **CONT-03 runtime acceptance remains open** until Rust native checks, real database migrations and live concurrency/tenant tests pass. See `docs/engineering/KF04_CONT03A_QUALIFICATION.md` and `docs/engineering/KF04_CONT03B_CANONICAL_CUTOVER.md`.

### CONT-04 — Publisher delivery certainty and worker lease lifecycle

- [x] Add typed platform publisher outcomes (`RetryableNotAccepted`, `PermanentNotAccepted`, `RateLimited`, `UnknownOutcome`) and conservative legacy default.
- [x] Add provider-neutral `BrokerTransport` / `BrokerEventPublisher` contract carrying stable event UUID, event type, routing topic and serialized envelope.
- [x] Derive broker idempotency identity from stable event UUID, not payload hash; keep it unchanged across relay retries.
- [x] Add relay lease renewal/heartbeat for long-running publish calls; heartbeat loss and hard deadline park delivery as Indeterminate.
- [x] Bound claimed batch size and in-flight publish concurrency; do not lease more records than can start immediately.
- [x] Bound publisher deadline and validate lease/heartbeat configuration; classify uncertainty conservatively.
- [x] Make expired lease recovery Indeterminate instead of blind retry; preserve explicit reconciliation path.
- [ ] Implement concrete provider clients and transport-specific certainty mapping (e.g., Kafka/NATS/RabbitMQ or the selected deployment broker).
- [ ] Prove provider idempotency/deduplication behavior and receipt persistence with a live broker; stable client key alone does not prove broker-side dedupe.
- [ ] Execute lost-ack-after-acceptance, process crash, socket timeout before/after dispatch, heartbeat DB outage and lease-reclaim broker tests.
- [ ] Define operational reconciliation evidence and operator authorization for Indeterminate events; do not blindly republish without proof or receiver idempotency.

**CONT-04 source status:** generic publisher contract, stable event identity, bounded worker and heartbeat/deadline logic are present. **No concrete broker client or live broker qualification exists in this repository yet.** See `docs/engineering/KF04_CONT04_PUBLISHER_CERTAINTY.md`.

### CONT-05 — Consumer inbox atomicity and security isolation

- [x] Add PostgreSQL and MySQL durable inbox tables with tenant-scoped unique `(tenant_scope_id, consumer_id, event_id)` identity.
- [x] Persist payload digest and schema identity; reject same event ID with changed bytes or schema.
- [x] Commit inbox marker, callback domain mutation and same-database outbox append in one SQL transaction.
- [x] Return duplicate outcome and cached response without rerunning a completed handler.
- [x] Explicitly roll back handler/finalization failures and require exactly one inbox marker finalization row.
- [x] Enforce tenant scope on PostgreSQL with transaction-local context/RLS and on MySQL with explicit adapter scope and query keys.
- [x] Author environment-gated PostgreSQL/MySQL tests for duplicate, conflict, transaction rollback and outbox atomicity (not executed here).
- [ ] Run inbox tests against actual PostgreSQL and MySQL servers under tenant and platform roles.
- [ ] Add retention/compaction policy, poison-message state, governed replay workflow, conflict quarantine and operator repair controls.
- [ ] Verify consumers never perform external side effects inside a retryable DB transaction unless the receiver supports an external idempotency key.
- [ ] Add concurrent duplicate-delivery stress tests and prove one committed database effect under process crashes.

**CONT-05 source status:** durable adapter source and atomic transaction callback are present. **Runtime acceptance and operational retention/replay policy remain open.** See `docs/engineering/KF04_CONT05_DURABLE_INBOX.md`.

### CONT-06 — Concurrency, performance and operations qualification

- [ ] Run multi-process claim/renew/finalize/reclaim race matrix against PostgreSQL and MySQL.
- [ ] Run process-kill, network-partition, broker-ack-loss, database-failover and connection-pool tenant-context injection.
- [ ] Benchmark throughput, p50/p95/p99 claim latency, lock wait, batch size, queue age, retry amplification and dead-letter growth.
- [ ] Run high-cardinality query plans and verify required indexes support claim, reconciliation, tenant and aggregate stream-head lookups.
- [ ] Emit low-cardinality metrics for pending/leased/indeterminate/dead-letter counts, lease remaining, stale fences, duplicate keys, publish certainty, reconciliation age and worker backpressure.
- [ ] Redact payloads, tenant identities, credentials and raw error details from logs/labels.
- [ ] Define and verify canary, migration, mixed-version rollout, rollback, repair and dead-letter replay runbooks.
- [ ] Approve numeric SLOs and alert thresholds from measured production-like baselines; do not invent targets before measurements.

**CONT-06 status:** design requirements and test entry points are documented; performance, resilience, telemetry and operational qualification have not been executed. See `docs/engineering/KF04_CONT06_OPERATIONS.md` and `docs/runbooks/KF04_OUTBOX_INBOX_OPERATIONS.md`.

### KF04-FINAL — Release acceptance

- [ ] Rust toolchain qualification passes: formatting, all enabled feature builds, Clippy, unit/integration/doc tests, dependency/security policy checks.
- [ ] PostgreSQL and MySQL clean install, upgrade and rollback migrations pass on supported versions.
- [ ] Live broker certainty, idempotency and lost-ack recovery tests pass for the selected provider.
- [ ] Multi-process chaos, performance, tenant-isolation and recovery matrix pass with retained logs and machine-readable evidence.
- [ ] Dashboards, alerts, SLOs, runbooks, owners, canary and rollback plan are approved.
- [ ] Compatibility/cutover plan disables the legacy relay before enabling the canonical `platform_outbox` relay; mixed-version rollback is rehearsed.
- [ ] All release blockers are closed and the KF04 release owner signs the final evidence bundle.

**KF04-FINAL status:** not accepted. Current environment can run source-level Python checks only; unavailable Rust and database infrastructure blocks release certification. See `docs/engineering/KF04_FINAL_ACCEPTANCE.md`.


---

## KF-05 — Distributed Coordination and Fenced Locks

### Objective

Provide one explicit coordination contract for cache locks, unique-job admission, scheduler overlap guards, leader election and cache singleflight. A lock lease controls admission; it does not by itself fence a protected database or external side effect. Protected resources must atomically reject stale fencing generations.

### Invariants

1. Every acquisition has a unique acquisition token and a fencing generation; holder/process identity is diagnostic only.
2. A live lock cannot be reacquired by reusing the same holder ID unless a separately specified re-entrant capability exists.
3. Release and renewal compare exact lease identity and generation.
4. Expired leases cannot be renewed or authorize protected work.
5. Fencing tokens are monotonic at the authority boundary and are checked by the protected resource in the same transaction as mutation.
6. Redis-local counters are not assumed durable across all replication/failover modes; approved topology assumptions must be explicit.
7. TTLs are positive and safely representable across backends; invalid values fail closed.
8. Process-local adapters are explicit local/test choices and cannot satisfy cluster-mode coordination.
9. Tenant scope is enforced at the port or derived from authenticated context.
10. Correctness-sensitive callers never force-release another holder's key. Unique-job release uses the exact acquisition handle.
11. Leader election uses lease epochs/fences; stale leaders cannot commit.
12. Singleflight cancellation/panic cannot strand state or leave followers waiting indefinitely.

### CONT-01 — Baseline audit and initial reference-lock hardening (source started)

- [x] Inventory cache locks, unique-job locks, Redis coordination, leader election and singleflight.
- [x] Record stale-release, missing-fence, process-local fallback and async-blocking failure modes.
- [x] Add unique acquisition token and fencing generation to `LockLease`; redact token in Debug.
- [x] Reject live same-holder reacquisition in the in-memory reference lock.
- [x] Fence in-memory renewal/release with holder, token and generation.
- [x] Reject empty/oversized identifiers and invalid/overflow TTL values.
- [x] Make Redis acquire + generation allocation atomic in Lua.
- [x] Make Redis release/renew compare the exact acquisition token.
- [x] Use a multiplexed async Redis connection; clone the multiplexed handle per operation instead of serializing all calls behind an application mutex.
- [x] Keep lock and fence keys in the same Redis Cluster hash slot using an encoded lock-ID component.
- [x] Bind the stored Redis lease value to both the acquisition token and fencing generation.
- [ ] Compile Rust and run unit/feature-matrix tests.
- [x] Author an explicitly ignored live Redis lease-turnover test that runs only with `REDIS_URL`.
- [ ] Execute Redis live conformance, turnover and failover tests.

**CONT-01 status:** audit and initial source hardening started; 20/20 source-conformance checks and 76/76 repository Python tests pass. Rust compilation and live Redis tests remain NOT RUN because the required toolchain/server are unavailable. This is not runtime-qualified. See `docs/engineering/KF05_CONT01_BASELINE_AUDIT.md`.

### CONT-02 — Canonical lease contract and durable fencing authority

- [x] Define `CoordinationScope` and non-zero `FencingToken`; bind scope + lock ID in authority allocation.
- [x] Explicitly document static-dispatch ports (return-position `impl Future`), not object-safe `dyn` traits.
- [ ] Finish typed coordination error taxonomy and complete backend capability contract.
- [x] Implement transactional PostgreSQL and MySQL monotonic fencing authorities with integer overflow checks and database-clock lease expiry.
- [x] Deny concurrent active lease allocation; renew/release require exact live generation; expired tokens are rejected even before successor allocation.
- [x] Add resource-side authority-row locking and same-transaction fence checks for protected mutations.
- [x] Add forward/reversible expiry migrations; legacy counter rows are expired at cutover.
- [x] Add PostgreSQL tenant RLS and `eghil_platform`-only platform namespace policy.
- [ ] Prove failover durability, MySQL hostile-tenant isolation and token exhaustion against live DBs.

### CONT-03 — Redis adapter correctness and lifecycle

- [x] Redis capability reporting, async multiplexed connection and explicit failover limitations.
- [x] Lua admission + local generation and same Redis Cluster hash slot for lock/counter keys.
- [x] Exact acquisition token comparisons on release/renew and ambiguous outcome documentation.
- [ ] Bounded connection/pool, reconnect and saturation behavior.
- [ ] Live timeout-after-command, partition, primary failover and cluster-slot tests.

### CONT-04 — Cache, unique-job and scheduler integration

- [x] Exact acquisition handles for unique jobs and scheduler locks.
- [x] Remove normal-path token-free force-release; worker adapters use compare-token cache release.
- [x] Reject cluster-mode startup in the example worker while only process-local coordination is configured.
- [ ] Add unique-job lease renewal/heartbeat for long-running handlers and separately authorized administrative release.

### CONT-05 — Leader election and singleflight

- [x] Fenced leader coordinator composition, exact lease handles and freshness-aware observations.
- [x] Cancellation/panic-safe process-local singleflight and bounded follower wait timeout.
- [ ] Multi-process leader turnover and production runtime integration qualification.

### CONT-06 — Security, resilience and performance

- [x] Author race, stale-token, cancellation and DB/Redis live integration test entry points.
- [x] Add source conformance guard and coordination operations runbook.
- [ ] Execute Redis failover, DB transaction race, tenant isolation and multi-process chaos tests.
- [ ] Produce contention/latency/renewal/pool benchmarks and measured SLO baselines.
- [ ] Implement metrics exporter, dashboards and alert rules.

### KF05-FINAL — Release acceptance

- [ ] Rust native build, feature matrix, formatting, Clippy and full tests pass.
- [ ] Redis live tests and approved failover tests pass.
- [ ] Durable fencing authority and resource-side checks are proven.
- [ ] Cache, unique jobs, scheduler, leader election and singleflight end-to-end tests pass.
- [ ] Security, tenant, chaos, load and operational evidence is retained.
- [ ] Release owner signs the immutable KF05 evidence bundle.

**KF05 status:** CONT-01 through CONT-06 source candidate assembled, including the durable lease-expiry correction and expiry migrations; runtime and operations gates remain OPEN. NOT ACCEPTED. See `docs/engineering/KF05_CONT02_06_IMPLEMENTATION.md` and `docs/runbooks/KF05_COORDINATION_OPERATIONS.md`. The repository currently lacks the declared `crates/build` workspace member; native build cannot be qualified until that is reconciled.


---

## KF-06 — Durable Workflow Runtime and Saga Orchestration

### Objective

Turn the existing P14.3 workflow/saga primitives into a durable, versioned, multi-worker workflow runtime. The current `DurableWorkflowEngine` is a process-local reference implementation backed by `RwLock<HashMap<...>>`; its historical type name does not imply process-restart durability. Production state must move behind durable repository and lease ports and reuse KF03 job lifecycle, KF04 outbox/inbox and KF05 fencing rather than inventing parallel mechanisms.

### Non-negotiable invariants

1. Every instance pins an immutable workflow definition version, digest and contract schema version.
2. Every step has a stable ID and immutable order; recovery never relies only on vector index.
3. Production state, step attempts, checkpoints, compensation, approval, timer and event history are durable.
4. Every state mutation is fenced by tenant scope, instance, execution generation, owner, exact token and authoritative expiry.
5. Protected resource mutations validate the fence in the same transaction as the mutation.
6. Step dispatch intent and idempotency identity are persisted before external effect invocation.
7. Ambiguous external outcomes become `Indeterminate`; no blind retry is allowed.
8. Step completion, checkpoint, state transition, workflow event and outbox wake-up commit atomically.
9. Compensation is a separately durable, idempotent forward action with its own attempts and uncertainty state; it is not rollback.
10. Compensation executes in reverse dependency order and records each result before advancing.
11. Human approval is bound to an authenticated principal, tenant, gate, policy version and idempotent decision identity.
12. Timer and deadline decisions use an authoritative database clock and durable leases.
13. Tenant/platform scopes are explicit in storage constraints, queries, event streams and operations.
14. Definition, payload, step count, fan-out, retry, compensation depth, concurrency and history retention are bounded.
15. Replay, repair, break-glass and definition migration are explicit, authorized and auditable.
16. Source guards do not count as native or production acceptance.

### CONT-01 — Baseline audit and reference-engine safety

- [x] Inspect `crates/platform-services/src/workflows/{engine,state_machine,step,compensation,workflow_definition}.rs` and workflow/saga integration tests.
- [x] Correct historical durability claims: the existing engine is process-local and not crash durable.
- [x] Add exact process-local execution token to reject same-instance concurrent runners.
- [x] Quarantine a running/compensating in-memory instance if execution future is cancelled or panics while an external effect may be in flight.
- [x] Validate workflow name and bounded unique non-empty step names; reject empty/oversized definitions.
- [x] Verify checkpoint contiguity, stable step-name match, bounds and latest-output consistency.
- [x] Reject unapproved execution, premature/unscheduled Waiting resume, terminal replay and externally-mutated state while locally executing.
- [x] Add regression tests for duplicate runner, cancellation quarantine, name mismatch, malformed definition, approval gate and terminal replay.
- [ ] Run Rust formatting, compile and Tokio tests in native CI; no Rust toolchain is available in the current environment.

**CONT-01 status:** source candidate implemented. This does not make the engine durable or cluster-safe. See `docs/engineering/KF06_CONT01_BASELINE_AUDIT.md` and `docs/engineering/KF06_CONT01_IMPLEMENTATION.md`.

### CONT-02 — Canonical workflow contracts and immutable definition registry

- [x] Define typed stable workflow IDs, step IDs, definition versions/digests, logical run generations, distinct fencing generations, attempt IDs, outcome certainty and typed errors.
- [x] Define async durable ports for workflow repository, immutable definition registry, execution lease, step attempts, checkpoints, compensation, approval, timers and event history.
- [x] Canonicalize definition manifests with explicit canonicalization version and SHA-256 digest; pin exact scope/workflow/version/digest and reject mutation of a registered version.
- [x] Add optimistic instance version, database-assigned append-only event sequence and atomic transition/step-completion commit contracts.
- [x] Define stable UUIDv5 effect identity derivation for forward and compensating effects; keep identity stable across retries and scoped to tenant/platform, instance, run generation, step and effect slot. Bind each intent to a validated normalized-request SHA-256 digest and reject same-effect/different-request conflicts.
- [x] Define payload, manifest, history page, fan-out, step-count, retry, timer/lease and compensation bounds.
- [x] Define atomic approval decision/gate resolution/instance transition/event commits, dual-control policy bounds, transactional timer scheduling/claim completion and complete compensation-plan/outcome persistence contracts.
- [x] Reject nil tenant scope and required nil command identities at contract write boundaries.
- [x] Add deterministic Rust contract tests for identity, digest, immutability, scope isolation, bounds, retry identity, outcome certainty, event/wakeup correlation, approval, timer, compensation and terminal state invariants.
- [ ] Add reusable cross-adapter conformance fixtures for every persistence port alongside CONT-03 SQL adapters; current reference conformance is limited to the in-memory definition registry.

**CONT-02 status:** source contract and reference registry candidate implemented; shared persistence-port fixtures and native Rust execution remain open. See `docs/engineering/KF06_CONT02_CANONICAL_CONTRACTS.md`.

### CONT-03 — PostgreSQL/MySQL durable persistence

- [x] Add paired PostgreSQL/MySQL forward and rollback migrations for immutable definitions, instances, append-only events, wake-ups, execution leases, step attempts, checkpoints, compensation records, approval gates/decisions and timers.
- [x] Add fixed `WorkflowAccessScope` authorization: platform and tenant namespaces are distinct; nil and cross-tenant scopes are rejected.
- [x] Implement PostgreSQL/MySQL immutable definition registration and exact-digest lookup.
- [x] Implement atomic workflow creation and optimistic state-transition commits, including initial/transition event append, wake-up enqueue, approval-gate creation and timer scheduling.
- [x] Implement database-clock execution lease acquire/renew/release with exact lease ID, owner and monotonic fencing generation predicates.
- [x] Implement durable step-intent creation/idempotency, atomic step completion/checkpoint/event/wake-up commit, and full compensation-plan/outcome persistence for both engines.
- [x] Implement ordered checkpoint reads and bounded append-only event reads.
- [x] Add PostgreSQL RLS policies to all workflow ledger tables; explicitly scope every MySQL query because MySQL has no native RLS.
- [x] Implement approval decisions on both engines with persisted-policy quorum, distinct-principal checks, idempotency and atomic instance/event/wakeup commit.
- [x] Implement database-clock timer claim/renew/complete/cancel on both engines using `SKIP LOCKED`, exact claim identity and monotonic fencing.
- [ ] Add reusable cross-adapter conformance fixtures for every persistence port and run PostgreSQL/MySQL live integration suites.
- [ ] Add query-plan/index review, lock-order analysis, bounded transaction review and migration upgrade/rollback execution matrix.

**CONT-03 status:** PostgreSQL/MySQL source adapters now implement all declared CONT-03 ports, including approval and timer lifecycles. Cross-adapter live conformance, migration upgrade/rollback execution, native Rust build and query-plan qualification remain open. Source conformance is not runtime proof. See `docs/engineering/KF06_CONT03_DURABLE_PERSISTENCE.md`.

### CONT-04 — Dispatcher, worker lifecycle and KF03/KF04/KF05 integration

#### CONT-04-01 — Bounded dispatcher and fenced step lifecycle (source candidate)

- [x] Add a bounded dispatcher admission semaphore with fail-fast backpressure and explicit graceful drain (`close_for_drain` / `wait_for_drain`).
- [x] Require `DurableWorkflowExecutionLeaseStore`; PostgreSQL/MySQL database-clock lease adapters implement the marker. A process-local lease fallback cannot be passed to the clustered dispatcher.
- [x] Add database-time heartbeat renewal, handler deadlines, lease-loss cancellation signal and exact workflow lease/fence on every outcome commit.
- [x] Revalidate immutable workflow manifests after loading from durable storage; abort handler and heartbeat tasks when the owning dispatch future is dropped, and classify handler panic/cancellation as indeterminate.
- [x] Add immutable process-local handler bindings keyed by exact definition scope/workflow/version/digest and stable step ID; compare the registered handler key to the manifest.
- [x] Persist step Intent before execution; atomically transition Intent -> Running and append `workflow.step.started` under the current lease in both database adapters.
- [x] Require durable Running state before an outcome commit; commit result, attempt terminal state, checkpoint, event and next wake-up atomically.
- [x] Add bounded deterministic jitter, database-relative delayed wake-ups, stable effect identity and stable per-attempt UUIDv5 identity.
- [x] Quarantine orphaned Running attempts and handler timeouts as Indeterminate; never blindly replay an external operation whose acceptance is unknown.
- [x] Avoid writing free-form handler failure text to the workflow event payload; persist typed failure class and bounded reason digest instead.

**CONT-04-01 status:** bounded dispatcher, exact version-pinned handler binding, fenced attempt lifecycle and KF04 outbox publication source paths are implemented. CONT-04-01 native Rust tests and live database/chaos qualification remain open; the separate KF03 job bridge is implemented as CONT-04-02 below. The workflow execution lease is database-authoritative; CONT-04-01 alone is not the complete KF03+KF04 runtime worker. See `docs/engineering/KF06_CONT04_DISPATCHER.md` and `docs/engineering/KF06_CONT04_01_QUALIFICATION.md`.

#### CONT-04-02 — KF03 durable job bridge (source candidate)

- [x] Map each transactional workflow wake-up to a deterministic UUIDv5 KF03 job ID qualified by platform/tenant scope; persist schema, queue, execution ID, due time, tenant and bounded job deadline.
- [x] Add an atomic queue-specific `JobStore::claim_from_queue` contract; the default fails closed, and InMemory/PostgreSQL/MySQL implementations filter both claim selection and queue-local expiry/retry-exhaustion sweeps so the workflow worker cannot claim or mutate unrelated queues.
- [x] Add paired PostgreSQL/MySQL queue-qualified claim, lease-expiry and deadline indexes with reversible migration files and manifest registration; query-plan review and index-size benchmarking remain runtime gates.
- [x] Add idempotent enqueue with duplicate-content verification; reject the same deterministic identity when payload, workflow instance, tenant, execution ID or job routing differs. Make the in-memory store enforce primary-key uniqueness to match SQL stores.
- [x] Add a bounded worker bridge that requires the same exact worker identity in KF03 and KF06, heartbeats the KF03 `(job_id, claim_generation, owner)` fence, cancels the dispatcher on claim loss, and fences completion/retry/quarantine outcomes.
- [x] Quarantine malformed or identity-mismatched dispatch jobs through fenced `kill_claim`; use normal fenced `fail_claim` only for retryable dispatch errors.
- [x] CONT-04-03 source: register a KF04 at-least-once outbox listener; atomically persist the inbox receipt, deterministic KF03 workflow job, wake-up consumption and inbox completion in one PostgreSQL/MySQL transaction. The listener returns success only after commit; no workflow handler runs in that transaction.
- [x] CONT-04-03 source: add bounded pending-wake-up replay/re-pump with `FOR UPDATE SKIP LOCKED`, durable consumer identity, payload-digest conflict detection, deterministic job verification and exact database `available_at` preservation.
- [x] CONT-04-03 source: compose both database adapters, dispatcher and queue-isolated workflow worker into `eghil-host-worker`; expose handler/definition/repository/dispatcher and health services, readiness, bounded polling, cancellation and 30-second drain.
- [x] CONT-04-03 source: fail closed when no immutable handler bindings are registered; defer a job with its current KF03 claim fence when the exact pinned handler is temporarily unavailable, rather than burning retries or dispatching a different handler.
- [ ] CONT-04-03 runtime: execute native Rust feature builds, rustfmt/Clippy/Tokio tests, PostgreSQL/MySQL transactions, outbox acknowledgement-loss/process-crash and multi-worker re-pump/claim tests.
- [ ] Execute migration install/rollback/reapply and review PostgreSQL/MySQL query plans plus index storage cost with representative queue cardinality.
- [ ] Execute stale-worker, lease-expiry, pause/resume, process-kill, uncertain external acceptance and DB-failover integration tests across KF03/KF04/KF05/KF06.

**CONT-04-02 status:** KF03 durable job-queue bridge source candidate implemented, including queue-isolated durable claims, idempotent wake-up-to-job identity, claim heartbeat and claim-fenced settlement. See `docs/engineering/KF06_CONT04_02_KF03_JOB_BRIDGE.md`.

**CONT-04-03 status:** PostgreSQL/MySQL inbox-to-job transactional handoff, pending wake-up re-pump and `eghil-host-worker` lifecycle composition are implemented at source level. Source evidence: 39/39 CONT-04-03 checks; 85/85 Python regression tests; 317/317 cross-increment source checks. Rust unit tests are authored but not executed. The host registers an at-least-once listener, verifies outbox metadata against the payload, exposes the workflow definition/repository/handler/dispatcher services, and runs the workflow queue only after handler bindings are registered. Runtime/native/database and chaos qualification remain open. See `docs/engineering/KF06_CONT04_03_INBOX_HANDOFF.md`, `docs/engineering/KF06_CONT04_03_QUALIFICATION.md`, `conformance/evidence/kf06-cont04-03-source.json`, `conformance/evidence/kf06-cont04-03-qualification.json` and `docs/runbooks/KF06_WORKFLOW_JOB_WORKER.md`.

### CONT-05 — Saga compensation, approval and timers

#### CONT-05-01 — Durable compensation lifecycle

- [x] Bind each compensation start to the exact scope, instance, run generation, effect identity and database-authoritative workflow lease.
- [x] Atomically transition `Intent`/`RetryableFailure` to `Running`, increment attempt count and append the lifecycle event.
- [x] Enforce persisted reverse ordinal: no later compensation starts until all earlier compensations succeeded.
- [x] Require a `Running` record before outcome commit; bind event ID to a semantic payload digest for uncertain-commit idempotency.
- [x] Exclude `Running`, `PermanentFailure` and `Indeterminate` records from automatic pending work; expose a separate reconciliation query.
- [x] Restrict pending/reconciliation queries to the active run generation, `Compensating` state and exact tenant/platform scope.
- [x] Execute registered, immutable compensation handlers through a bounded runner with lease heartbeat and deadline cancellation (CONT-05-02 source candidate).
- [ ] Enforce fencing at each protected resource adapter, not only at the workflow ledger.
- [ ] Execute PostgreSQL/MySQL race, rollback, process-crash and external-acceptance reconciliation tests.

**CONT-05-01 status:** durable compensation lifecycle source candidate implemented for PostgreSQL/MySQL; source guard 27/27 and repository Python regression 86/86 passed on 2026-11-21. Native Rust and live DB qualification are not run. The orchestration runner and resource-side fence integration remain CONT-05-02 work. See `docs/engineering/KF06_CONT05_01_SAGA_COMPENSATION_LIFECYCLE.md`, `docs/engineering/KF06_CONT05_01_QUALIFICATION.md`, `conformance/evidence/kf06-cont05-01-qualification.json` and `docs/runbooks/KF06_SAGA_COMPENSATION.md`.

#### CONT-05-02 — Compensation runner and resource fencing (source candidate)

- [x] Add immutable version-pinned compensation handler registry keyed by exact definition reference, source step, compensation step and manifest handler key.
- [x] Add bounded one-item-per-invocation compensation runner, fail-fast admission, drain and no-local-queue policy.
- [x] Add database lease heartbeat, handler deadline, cancellation, panic classification, abort-on-drop and stale-lease refusal.
- [x] Expose stable EffectId provider idempotency key and stored request digest to handlers.
- [x] Apply immutable source-step retry policy only to proven-not-accepted outcomes; classify timeout/panic/cancellation as Indeterminate and do not auto-replay.
- [x] Add PostgreSQL/MySQL transaction-bound workflow-lease verification helpers for protected resource adapters; heartbeat renewal calls have an explicit deadline.
- [ ] Instrument every application resource adapter with KF05 resource-specific token validation in the same transaction as its protected mutation; per-workflow fence generations are not comparable across workflows.
- [ ] Add provider lost-ack/idempotency tests, PostgreSQL/MySQL resource-fence integration, multi-process lease-turnover and process-crash tests.
- [ ] Compose the compensation runner and immutable bindings into `eghil-host-worker` readiness and graceful drain.

**CONT-05-02 status:** source candidate implemented for the runner/registry, workflow lease heartbeat with bounded renewal-call deadline, stable provider idempotency identity, bounded proven-not-accepted retries and PostgreSQL/MySQL transaction-bound workflow lease checks. Source guard 31/31 and repository Python regression 87/87 passed on 2026-11-21. Application-specific shared-resource fencing, provider acceptance/lost-response tests, host composition and native/live DB qualification remain open. `WorkflowLease.fence_generation` is per-instance and MUST NOT be reused as the KF05 resource-scoped token for resources shared across workflows. See `docs/engineering/KF06_CONT05_02_COMPENSATION_RUNNER.md`, `docs/engineering/KF06_CONT05_02_QUALIFICATION.md` and `docs/runbooks/KF06_SAGA_COMPENSATION_RUNNER.md`.

#### CONT-05-03 — Approval and timer operations

##### CONT-05-03-01 — Authenticated approval operations (source candidate)

- [x] Add a host-authenticated actor capability; decisions do not accept principal or scope from request payloads.
- [x] Add an authoritative policy authorizer port and require its policy version to equal the persisted gate version.
- [x] Read database-clock gate snapshots and persisted idempotency decisions; return exact prior decisions on safe retries.
- [x] Compose bounded optimistic decision retries; the adapter remains authoritative for expiry, quorum, distinct-principal checks and the atomic decision/event/wakeup transaction.
- [x] Add bounded database-clock approval expiry sweeps for PostgreSQL/MySQL; lock instance before gate, fail only WaitingForApproval instances and append an immutable expiry event in the same transaction.
- [x] Add scoped unresolved-expiry indexes and reversible PostgreSQL/MySQL migration pairs.
- [ ] Execute native Rust tests, live PostgreSQL/MySQL approval races, policy rollover and tenant/platform isolation tests.

**CONT-05-03-01 status:** authenticated approval-service and expiry-sweep source candidate implemented. The source guard passes **30/30**; the repository Python regression suite passes **88/88** (2026-11-21). Idempotent retries re-authorize the principal against the gate's pinned policy and verify immutable policy/expiry fields before returning workflow data. Native Rust compilation, host auth/policy wiring, live PostgreSQL/MySQL race qualification, policy-rollover E2E and tenant/platform adversarial tests remain OPEN. See `docs/engineering/KF06_CONT05_03_01_APPROVAL_OPERATIONS.md`, `docs/engineering/KF06_CONT05_03_01_QUALIFICATION.md`, `conformance/evidence/kf06-cont05-03-01-source.json`, `conformance/evidence/kf06-cont05-03-01-qualification.json` and `docs/runbooks/KF06_APPROVAL_OPERATIONS.md`.

##### CONT-05-03-02 — Durable timer and event-wait operations

###### CONT-05-03-02-01 — Bounded timer worker, suspension/resume and absolute workflow deadlines (source candidate)

- [x] Add a bounded timer worker with immediate-start claim limits, exact claim heartbeat, bounded claim/renew/complete calls and deterministic timer event/wakeup identity.
- [x] Implement PostgreSQL/MySQL database-clock timer claim, monotonic claim fences, exact renewal/completion and atomic event plus KF04 wake-up persistence.
- [x] Add timer suspension/resume with database-clock remaining delay and atomic terminal timer cancellation.
- [x] Derive absolute workflow deadlines from the immutable pinned definition manifest; preserve deadlines while suspended.
- [x] Add bounded PostgreSQL/MySQL deadline candidate discovery and lease-first expiry transactions; quarantine in-flight step/compensation outcomes as indeterminate.
- [x] Reject workflow lease acquire/renew, timer renewal/completion and compensation resource authorization after absolute deadline; keep exact committed timer event retries idempotent.
- [x] Add reversible PostgreSQL/MySQL migration pair, deadline indexes, legacy lease-row backfill and rollback-safe timer remaining-time conversion.
- [x] Add source guard, operational runbook and qualification evidence.
- [ ] Run Rust formatting/build/Clippy/Tokio tests and live PostgreSQL/MySQL clean-install/upgrade/rollback/locking/race tests.
- [ ] Integrate recurring timer and deadline loops into `eghil-host-worker`; add readiness, health, shutdown, metrics and alerts.
- [ ] Run multi-process deadline-vs-completion, timer-claim turnover, suspension-vs-renewal, process-kill and DB failover chaos; measure timer and deadline SLOs.

**CONT-05-03-02-01 status:** source candidate implemented; source guard **50/50** and repository Python regression **90/90** passed on 2026-11-21. Rust/native/live DB/multi-process tests were not run. Timer worker and deadline sweeper are service APIs, not host-wired recurring loops. Shared cross-workflow resource writes still require application-specific KF05 resource fencing. Timer poison/dead-letter policy is not defined. See `docs/engineering/KF06_CONT05_03_02_01_TIMER_DEADLINE_OPERATIONS.md`, `docs/engineering/KF06_CONT05_03_02_01_QUALIFICATION.md`, `docs/runbooks/KF06_TIMER_OPERATIONS.md`, `conformance/evidence/kf06-cont05-03-02-01-source.json` and `conformance/evidence/kf06-cont05-03-02-01-qualification.json`.

###### CONT-05-03-02-02 — Durable event-wait registration and signal matching (source candidate)

- [x] Add typed wait/signal contracts, one-shot event-wait ledger and scoped durable signal inbox.
- [x] Derive signal scope and producer principal from the authenticated host actor; require a policy-backed authorizer before every store call, including idempotent retries.
- [x] Bind immutable signal payload digest, producer, run generation, event type, correlation key and retention to a stable signal ID; reject changed-content ID reuse.
- [x] Atomically support signal-before-wait FIFO consumption and signal-after-wait matching, with the workflow-instance row as the serialization point.
- [x] Resolve timeout-vs-signal using database time and exact timer/wait identity; enforce shared `instance -> timer -> wait` lock order in both adapters.
- [x] Persist matched-signal provenance and append workflow event plus KF04 wake-up in the same transaction; defer wake-up for `MatchedSuspended` until explicit resume.
- [x] Expire unmatched signals with bounded `SKIP LOCKED` housekeeping; cancel waits and expire pending signals on terminal transitions.
- [x] Add reversible PostgreSQL/MySQL migration v10, root migration mirrors, source guard, engineering/qualification docs and runbook.
- [ ] Add and execute PostgreSQL/MySQL race, replay, expiry, cross-tenant and multi-process integration tests.
- [ ] Wire the host identity/policy authorizer and supervised signal-expiry loop; add readiness, metrics, alerts and shutdown.
- [ ] Run Rust formatting/build/Clippy/Tokio tests, DB clean-install/upgrade/rollback, chaos and performance qualification.

**CONT-05-03-02-02 status:** source candidate implemented; source guard **38/38** passed. Repository Python regression: **92/92 passed** (`python -m pytest -q scripts/tests`). This is not native Rust, live SQL, multi-process or production acceptance. MySQL shared-credential tenant isolation is not equivalent to PostgreSQL RLS. See `docs/engineering/KF06_CONT05_03_02_02_EVENT_WAIT_SIGNAL_OPERATIONS.md`, `docs/engineering/KF06_CONT05_03_02_02_QUALIFICATION.md`, `docs/runbooks/KF06_EVENT_WAIT_OPERATIONS.md` and the source/qualification evidence JSON.

#### CONT-05-04 — Governed operator recovery (IN PROGRESS)

##### CONT-05-04-01 — Durable recovery governance ledger (source candidate)

- [x] Define typed intents for quarantine release, replay and forward definition migration with narrow allowed workflow source states.
- [x] Require authenticated actor context and injected policy authorization; pin policy version and re-authorize idempotent retries against that version.
- [x] Enforce requester/approver separation, distinct principals, immutable votes and a bounded 2–8 approval quorum.
- [x] Constrain security-incident break-glass to a privileged authorizer, full dual-control quorum, evidence and a five-minute approval TTL; no scope/fence bypass.
- [x] Bind requests/decisions to expected workflow state, instance version and run generation under the database instance-row lock.
- [x] Add database-clock expiry and a bounded expiry sweeper; decision path independently rejects expired actions.
- [x] Add PostgreSQL and MySQL durable action, approval and audit persistence with reversible migration v11.
- [x] Add append-only approval/audit records and a hash chain bound to tenant/platform scope, instance, action and canonical payload.
- [x] Add source-conformance tests and operator recovery engineering/runbook documentation.
- [ ] Run native Rust formatting/build/test/Clippy/doc tests.
- [ ] Run PostgreSQL/MySQL clean-install, upgrade, rollback, RLS/scope, concurrency and failover tests.
- [ ] Integrate the approved host identity and policy provider; add production API and supervised expiry worker.

**CONT-05-04-01 status:** source candidate implemented; source guard **35/35** and repository Python regression **94/94** passed on 2026-11-21. Migration manifest parsing and PostgreSQL/MySQL migration mirrors passed source-level checks. Rust compilation, live database migration/concurrency, host identity/policy integration, multi-process chaos and recovery execution were not run or are not implemented. Release state: `NOT_ACCEPTED_BLOCKED`. This increment does not execute recovery operations and is not production accepted; see `docs/engineering/KF06_CONT05_04_01_QUALIFICATION.md` and `conformance/evidence/kf06-cont05-04-01-qualification.json`.

##### CONT-05-04-02 — Fenced governed recovery executor (IN PROGRESS)

###### CONT-05-04-02-01 — Durable execution claims and lease lifecycle (source candidate)

- [x] Add typed execution records and certainty-oriented outcomes; only proven `RetryableNotAccepted` permits a later attempt.
- [x] Require a host-authenticated worker capability and injected pinned-policy authorizer on claim, heartbeat and outcome report.
- [x] Require the host to supply a stable execution request ID; preserve per-attempt claim identity in a separate ledger so an ambiguous request retry cannot silently allocate a second claim.
- [x] Recheck workflow scope, status, expected state, instance version, run generation, absolute deadline, action approval expiry and persisted quorum under database locks.
- [x] Reuse existing KF05 PostgreSQL/MySQL fencing authority for execution claim allocation, same-transaction projection validation, exact renewal and release; no second epoch counter.
- [x] Add exact-owner heartbeat and finish predicates; stale execution ID, claim token, worker, attempt or fence is rejected.
- [x] Add bounded expiry reconciliation; expired claims become `Indeterminate`, carry governed evidence provenance and never automatically retry.
- [x] Require an opaque evidence reference for every terminal execution outcome.
- [x] Add PostgreSQL/MySQL durable current-action projection and per-attempt history tables, expiry indexes, scope constraints, PostgreSQL RLS and reversible migration v12.
- [x] Add source conformance guard, qualification record, engineering specification and operator runbook.
- [ ] Run native Rust 1.92 format/build/unit/integration/doc/Clippy matrix.
- [ ] Run PostgreSQL/MySQL v11-to-v12 clean-install/upgrade/rollback and concurrent claim/heartbeat/finish/expiry tests.
- [ ] Integrate host workload identity, pinned-policy provider, stable request-ID propagation, bounded worker loop and expiry reconciler; add readiness, shutdown, metrics and alerts.

**CONT-05-04-02-01 status:** source implementation candidate assembled; final source guard **49/49** and repository Python regressions **96/96** passed on 2026-11-22. The qualification JSON also records migration-manifest parsing and byte-identical PostgreSQL/MySQL root migration mirrors. Native Rust 1.92, live SQL, multi-process failover, host identity/policy integration and production acceptance remain open. This increment establishes execution ownership only; it does not yet run recovery handlers or atomically mutate workflow domain state/outbox. See `docs/engineering/KF06_CONT05_04_02_01_FENCED_EXECUTION_CLAIMS.md`, `docs/engineering/KF06_CONT05_04_02_01_QUALIFICATION.md` and `docs/runbooks/KF06_RECOVERY_EXECUTION.md`.

###### CONT-05-04-02-02 — Operation-specific fenced recovery-handler contracts (IN PROGRESS)

- [x] CONT-05-04-02-02-01: add exact immutable-definition handler registry, projection/migration handler contracts, source-store ports and PostgreSQL/MySQL exact scoped event/attempt reads.
- [x] CONT-05-04-02-02-01: add typed quarantine/projection/provider-replay/definition-migration prepared mutations; validate evidence references, payload bounds, mapping proof and dry-run proof digests.
- [x] CONT-05-04-02-02-01: derive stable resource-specific KF05 lock identities distinct from the execution-claim fence.
- [x] CONT-05-04-02-02-01: define the single atomic commit port and require domain mutation + workflow event + KF04 outbox + hash-chained audit + execution/attempt terminalization in one SQL transaction.
- [ ] CONT-05-04-02-02-02: implement `WorkflowRecoveryOperationCommitStore` for PostgreSQL and MySQL with exact row-lock order, same-transaction execution/resource fence validation and atomic domain/event/outbox/audit writes.
- [ ] Add operation-specific SQL mutation handlers for quarantine release, deterministic projection replay and immutable definition migration; enforce exact instance/run/definition and source-record preconditions.
- [ ] Wire provider idempotency adapter and authoritative quarantine verifier; timeout/lost acknowledgement remains indeterminate unless non-acceptance is proven.
- [ ] Integrate host-supervised execution heartbeat, deadline/cancellation and handler readiness for exact immutable definition bindings.
- [ ] Prove duplicate commit idempotency, provider lost-ack, stale execution/resource fence, tenant/platform isolation, rollback, crash recovery and multi-worker races on live infrastructure.

**CONT-05-04-02-02-01 status:** source candidate implemented for operation-specific handler contracts, exact PostgreSQL/MySQL source reads and mutation preflight. Final source guard **26/26** and repository Python regressions **98/98** passed on 2026-11-22. The atomic commit port is defined but neither SQL adapter implements it yet. Rust compilation, live SQL, host heartbeat/provider wiring and production acceptance remain blocked. Do not enable operator recovery through this increment alone. See `docs/engineering/KF06_CONT05_04_02_02_01_OPERATION_HANDLERS.md`, `docs/engineering/KF06_CONT05_04_02_02_01_QUALIFICATION.md` and `docs/runbooks/KF06_RECOVERY_OPERATION_HANDLERS.md`.

### CONT-06 — Security, resilience, performance and operations

- [ ] Execute tenant/platform adversarial isolation matrix for list/get/mutate/event/approval/replay and payload access.
- [ ] Run multi-process claim/renew/complete/compensate races, process-kill, network partition, DB failover and broker-ack-loss chaos.
- [ ] Benchmark create/claim/step/checkpoint/timer/compensation throughput and p50/p95/p99 latency at realistic cardinality.
- [ ] Add low-cardinality metrics, traces, dashboards and alerts for queue age, workflow age, step latency, lease loss, indeterminate outcomes, compensation lag, approval age and timer lag.
- [ ] Define SLOs from measured baselines; add backup/restore, retention, migration, mixed-version rollout, canary and rollback drills.
- [ ] Obtain security, operations and release-owner sign-off with immutable evidence.

### KF06-FINAL — Release acceptance

- [ ] Native Rust feature matrix, rustfmt, Clippy, unit/integration/doc tests pass.
- [ ] PostgreSQL/MySQL clean-install, upgrade and rollback migrations pass on pinned supported versions.
- [ ] Multi-worker process-loss, stale-fence, side-effect uncertainty and compensation recovery tests pass.
- [ ] Immutable definition compatibility, approval policy, timer and replay controls pass security review.
- [ ] Tenant isolation, payload privacy, observability, SLO, performance and chaos evidence retained.
- [ ] Runbooks, owner, canary, restore and rollback plans approved; release owner signs final acceptance.

**KF06 status:** CONT-01 through CONT-04-03 source candidates are implemented. CONT-05-01 supplies durable compensation lifecycle; CONT-05-02 adds the bounded compensation runner and transaction-bound workflow-lease helpers; CONT-05-03-01 adds authenticated approval operations and expiry sweeps (30/30 source checks; 88/88 Python regressions); CONT-05-03-02-01 adds bounded timer/deadline service APIs, suspension/resume and deadline sweeps (50/50 source checks; 90/90 Python regressions). Application-specific shared-resource KF05 fencing, production host/auth/worker-loop composition, PostgreSQL/MySQL runtime qualification for CONT-05-03-02-02, CONT-05-04-01 adds the governed recovery request/dual-control ledger as a source candidate; CONT-05-04-02-01 adds policy-reauthorized, KF05-fenced execution claims, per-attempt history and expired-claim quarantine as a source candidate. Operation-specific handlers and atomic domain/event/outbox execution in CONT-05-04-02-02, native Rust/live database/multi-process chaos/performance qualification and production acceptance remain open. CONT-05-03-02-02 has a 38/38 source conformance pass and 92/92 Python regression pass; these are not runtime acceptance. See `docs/engineering/KF06_DURABLE_WORKFLOW_RUNTIME.md`, `docs/engineering/KF06_CONT03_DURABLE_PERSISTENCE.md`, `docs/engineering/KF06_CONT04_02_KF03_JOB_BRIDGE.md`, `docs/engineering/KF06_CONT04_03_INBOX_HANDOFF.md`, `docs/engineering/KF06_CONT05_01_SAGA_COMPENSATION_LIFECYCLE.md`, `docs/engineering/KF06_CONT05_03_02_01_TIMER_DEADLINE_OPERATIONS.md`, `docs/engineering/KF06_CONT05_03_02_02_EVENT_WAIT_SIGNAL_OPERATIONS.md`, `docs/runbooks/KF06_EVENT_WAIT_OPERATIONS.md`, `docs/runbooks/KF06_WORKFLOW_JOB_WORKER.md`, `docs/runbooks/KF06_SAGA_COMPENSATION.md` and `docs/runbooks/KF06_TIMER_OPERATIONS.md`.


## KF06 end-to-end closure audit (2026-11-22)

- [x] Inspect the uploaded CONT-05-04-02-02-01 source archive, Cargo workspace, KF06 backlog, acceptance contract, workflow modules, SQL migration chain and host-worker composition.
- [x] Re-run repository Python regressions after adding the closure auditor: **101 passed, 0 failed** (`python3 -m pytest -q scripts/tests`).
- [x] Add `scripts/kf06_closure_audit.py` and tests. The audit is static-only and exits non-zero while blockers exist.
- [x] Add `conformance/kf06/closure-audit.json`, `conformance/kf06/closure-matrix.json` and `docs/engineering/KF06_END_TO_END_CLOSURE_PLAN.md`.
- [ ] Resolve KF00 missing `crates/build` by restoring exact source or approving a complete retirement/migration ADR. No stub is permitted.
- [ ] Complete pinned Rust 1.92 workspace metadata, format, all-target check, all-features test, doc-test and Clippy matrix.
- [ ] Implement PostgreSQL and MySQL `WorkflowRecoveryOperationCommitStore` atomically and complete CONT-05-04-02-02 operation-specific persistence.
- [ ] Wire timer, deadline, approval-expiry, event-wait/signal, compensation and recovery loops into supervised `eghil-host-worker` lifecycle.
- [ ] Add reusable cross-adapter conformance fixtures and run live migration/upgrade/rollback/RLS/lock/race suites on both databases.
- [ ] Complete CONT-06 isolation, chaos/failover, provider uncertainty, backup/restore, benchmark, telemetry, SLO and operational sign-off evidence.
- [ ] Obtain release-owner approval and mark KF06 accepted only after every `KF06-FINAL` gate passes.

**Disposition:** KF06 remains `NOT_ACCEPTED_BLOCKED`. The 101/101 Python result validates repository scripts and source guards only; it does not prove Rust compilation, SQL behavior, process coordination, failover or production fitness.


---

## KF-08 — Persistence, dialects, migrations, query engine and ORM

**Disposition: NOT ACCEPTED.** This section records source-level repairs made during the KF08 gap-closure pass. It is not a release certificate.

### Source repairs applied

- [x] Make `database/migrations-pairs/manifest.toml` the runtime authority for dialect selection; validate PostgreSQL and MySQL variants, unknown entries, duplicate numeric versions, file references, path safety and non-empty SQL.
- [x] Partition 24 allowlisted legacy irreversible migrations to SQLx and 16 reversible migrations to the pair runner; avoid duplicate DDL.
- [x] Merge SQLx single-file and reversible pair migrations into one ascending numeric-version stream for both engines. Reserve one pair batch per migration invocation, even though the ordered orchestrator applies pairs one at a time.
- [x] Authenticate SQLx-to-pair ledger adoption against the exact SQLx SHA-384 checksum; record pair SHA-256 checksums and MySQL DDL attempt state.
- [x] Refuse pair rollback when a later forward-only SQLx migration has already been applied.
- [x] Add PostgreSQL transaction-local tenant GUC handling to ORM statement transactions and adapter-specific PostgreSQL/MySQL transaction sessions with lock lifetime, identity map, insert/update/delete and commit/rollback.
- [x] Constrain raw ModelStore reads to one physical source and reject joins, CTEs, derived relations, set branches, raw expressions and nested subqueries; cap rows at 500 and offset at 10,000.
- [x] Replace MySQL generic `DO UPDATE` rendering with a fail-closed unsupported result when the explicit conflict target cannot be honored; retain target-aware locked lookup in MySQL ModelStore.
- [x] Keep MySQL non-INSTANT schema changes fail-closed; remove the unsafe concurrent-write shadow-copy fallback.
- [x] Add environment-gated shared ModelStore and transaction-session conformance tests for PostgreSQL and MySQL.
- [x] Add static regression guards; `PYTHONPATH=. python3 -m pytest -q scripts/tests` — **139 passed**.

### Remaining blockers — do not mark complete

- [ ] Restore exact `crates/build` source or approve a reviewed retirement/migration ADR. Do not add an empty placeholder.
- [ ] Run Rust 1.92.0 `cargo metadata --locked`, `cargo fmt --check`, workspace check/test/Clippy/doc tests. This environment has no `cargo`, `rustc` or `rustfmt`; current Rust changes are uncompiled.
- [ ] Run clean install, upgrade, rollback and reapply on supported PostgreSQL/MySQL versions with migration checksums, restricted principals, failure injection and concurrent readers/writers.
- [ ] Implement a safe supported MySQL non-INSTANT migration pathway. Current implementation intentionally refuses these migrations; no unsafe copy fallback is enabled.
- [ ] Implement a shared cross-adapter Unit of Work that joins ModelRuntime operations, `create_many`, hooks, audit and outbox to one transaction/commit boundary. Adapter sessions alone do not complete this requirement.
- [ ] Implement a bounded MySQL statement deadline/cancellation policy for DML and DDL; current SELECT execution cap and lock-wait timeout are not a general query deadline.
- [ ] Extend migration metadata with dependency and server-version constraints, signed actor/build provenance, backup/restore gates and deterministic repair/reconciliation for partially applied non-transactional DDL.
- [ ] Execute the authored PostgreSQL platform/tenant-role and MySQL adapter conformance/race tests; add query-plan, lock/deadlock, multi-process, cancellation, rollback and restore evidence.
- [ ] Fix the workspace integrity blocker (`crates/build`) and obtain Git/commit-bound evidence for the release candidate.

**Acceptance rule:** KF08 remains `NOT_ACCEPTED` until every code path compiles and the same required persistence/ORM/migration contract passes on the supported live PostgreSQL and MySQL matrix under production-like roles, including failure and concurrency tests. Python static guards are not Rust or database proof.

---

## KF09 — Identity, authentication, sessions, authorization and delegated authority

**Disposition: NOT_ACCEPTED_BLOCKED.** The source includes durable per-principal direct and role-based grants, request-time authorization hydration, authenticated administrative grant mutations, append-only actor-attributed audit events, strict JWT revocation, session authority checks, Ed25519 JWS verification, durable delegated grant persistence and a shared Redis-backed rate limiter wired to admission, named routes and credential endpoints. It remains blocked by verified bootstrap/enrollment, delegation actor/effect boundaries, credential-reset concurrency, full federation integration, live Redis/DB qualification and native Rust qualification.

### Source implementation completed in this increment

- [x] Strict inbound HS256 JWT profile with bounded key ring/KID, issuer/audience, `iat`/`nbf`/`exp`/`jti` and lifetime validation.
- [x] Durable PostgreSQL/MySQL JTI revocation and issuer/subject cutoff stores with migration pairs and SQLx mirrors.
- [x] Host production posture refuses process-local JWT revocation storage when `app.jwt` is enabled.
- [x] Logout propagates revocation failure; password reset revokes PATs, JWTs and sessions before password replacement (still not one atomic credential transaction).
- [x] Live principal and tenant membership checks for sessions, PATs and JWTs; malformed present tenant claims fail closed.
- [x] Session exact-deadline expiry, atomic store APIs, session rotation, live authority middleware and stale-session refusal.
- [x] Require stable `EGHIL_SESSION_SECRET` (minimum 32 bytes) for sessions in Staging/Prod.
- [x] Scope graph rejects cross-tenant parent/child links and mismatched tenant grants.
- [x] Ed25519 compact-JWS federation verifier validates signature before claim mapping; claims and mappings are bounded. This is not full OIDC/SAML integration.
- [x] Durable PostgreSQL/MySQL delegated-grant persistence with tenant-composite parent references, parent-chain validation, attenuation, expiry, revocation tombstones and concurrent ancestor locking.
- [x] Agent execution rejects tool steps before `Running` and completion before `Running`; summaries bounded.
- [x] Staging/Prod public self-service registration cannot create a tenant membership edge without a separate invitation/enrollment authority.
- [x] Staging/Prod boot-time capability compatibility vector defaults to empty; runtime authorization loads real principal-specific grants.
- [x] Durable tenant-scoped authorization roles, role-capability grants, membership-role assignments and direct grants for both PostgreSQL and MySQL.
- [x] Request-time authorization hydrator combines active direct grants, role assignments, role capabilities, ABAC condition branches, scope paths, expiry and authoritative revision; PAT/JWT/session requests fail closed if hydration fails.
- [x] Verified-host administration service derives actor/tenant attribution from trusted context and enforces management capabilities before create/assign/revoke/deactivate.
- [x] Grant/role/assignment mutation and audit insert share one SQL transaction; database time controls grant creation and expiry validation.
- [x] Append-only `authorization_audit_events` records action, actor, subject, metadata and a SHA-256 payload digest. Database triggers require an active actor membership and prohibit update/delete; this is not a chained/tamper-proof external ledger.
- [x] SQLx migration mirrors match the reversible pair scripts; MySQL rollback duplicate-FK defect removed.
- [x] KF09 identity/authority guard **71/71 passed** in the prior increment; after peer-aware distributed-throttle integration the guard is **87/87 passed** and repository Python regression suite remains **154/154 passed**.

### Remaining implementation/acceptance work

- [ ] Provide a secure first-operator bootstrap path. The administration service is registered internally but no production root grant can be self-created; do not add an unauthenticated HTTP/admin bypass. Design a one-time offline provisioning command or signed external bootstrap authority with replay-safe consumption and audit.
- [ ] Expose tenant administration through a supported API/UI only after a verified human/host execution context is available end to end; define request schemas, CSRF/step-up policy, pagination and audit access. Current administration service is an internal host service, not a public management API.
- [ ] Implement tenant-controlled invitation/enrollment with tenant admin authorization, subject/email binding, expiry, single-use atomic consumption, replay protection and membership creation.
- [ ] Implement verified delegation root issuance, child delegation and revocation APIs bound to a live human issuer or cryptographically authenticated workload identity. Current mutation methods remain unavailable to untrusted callers.
- [ ] Wire a real supervised agent tool dispatcher. Grant resolution must be coupled to KF05 resource-scoped fencing, idempotency, audit and durable step intent/outcome at the effect boundary.
- [ ] Make password replacement, PAT revocation, JWT subject epoch/cutoff and session revocation atomic or protected by a monotonic credential epoch checked during every credential and session issuance. Prove reset-vs-login races.
- [x] Replace process-local credential throttle buckets with the async `RateLimitStore` port and atomic Redis Lua/EVAL token bucket. Admission, named route and credential throttles share the same host-injected store; Staging/Prod boot requires Redis and backend errors return 503 rather than falling back to local state. Credential controls use independent hashed account, source-peer and source/account-pair buckets.
- [x] Derive rate-limit identity from the accepted TCP peer; trust `X-Forwarded-For` only when the immediate peer is inside configured trusted-proxy ranges. Ignore caller-supplied `X-Rate-Key` entirely; caller-selected bearer text cannot rotate source-IP buckets. Credential throttling independently limits source, normalized account identity and source/account pair to resist source rotation and account spraying.
- [x] Require Redis bounded `maxmemory` plus `maxmemory-policy noeviction`; size key retention to at least a full refill interval and preserve timestamps against Redis server clock rollback.
- [ ] Run live Redis concurrency, restart, memory-pressure/OOM, noeviction, failover and multi-instance conformance tests; define Redis TLS/network ACL and backup/restore operations.
- [ ] Integrate federation with a complete login lifecycle: OIDC discovery, authorization code + PKCE, state/nonce, remote JWKS rotation/cache, persistent external identity mapping, account linking, logout; implement SAML only if declared in supported scope.
- [ ] Define and prove token revocation retention/purge without weakening live-token checks; reject duplicate JSON member names and test JWT parser interoperability.
- [ ] Decide whether verified email is required for authentication; enforce the selected policy consistently.
- [ ] Add reusable cross-adapter identity/session/JWT/delegation/authorization fixtures and live PostgreSQL/MySQL transaction, RLS, lock, race, migration and failover suites.
- [ ] Restore exact `crates/build` source or approve complete retirement/migration ADR; do not create a placeholder.
- [ ] Run Rust 1.92.0 metadata, format, check, test, doc-test and Clippy matrix; current environment lacks Cargo/Rust.
- [ ] Add identity/security telemetry, operational runbooks, secret rotation, restore and multi-instance rollout evidence.

**Acceptance rule:** KF09 may be accepted only when bootstrap and tenant enrollment are authority-backed; delegated mutations and effects are authenticated/fenced; password reset and rate limits are safe under concurrent multi-instance operation; federation scope is explicitly integrated or excluded; Redis and SQL-backed conformance pass under failure injection; and the same contract passes on native Rust plus live PostgreSQL/MySQL. Static checks are not runtime proof.

---

## KF10 — Tenant authority, isolation and lifecycle

**Disposition: NOT_ACCEPTED.** See `docs/engineering/KF10_TENANT_AUTHORITY_ISOLATION_LIFECYCLE.md` for source changes, rollout precautions, evidence boundaries and acceptance blockers.

### Candidate implementation

- [x] Tenant-qualified ownership declaration, lookup and scope compatibility.
- [x] Canonical tenant scope path validation; reject mixed-tenant effective scope grants.
- [x] Tenant binding in `ScopeSnapshot`; reject non-empty scope snapshots without a matching tenant binding.
- [x] Verified-host tenant context accessors and metadata upsert immutability.
- [x] Quarantine/export/delete/restore lifecycle states and checked resource quota arithmetic in the in-memory reference service; ordinary suspension cannot clear quarantine.
- [x] PostgreSQL per-tenant login mapping keyed by `session_user`, restrictive identity RLS, FORCE RLS and reduced default grants.
- [x] MySQL dedicated schema/principal registry with grant inspection and checkout identity probes, including matched-host wildcard rejection.
- [x] MySQL execution backend refuses tenant work on the legacy shared pool; tenant pool registry required.
- [x] Reversible PostgreSQL/MySQL migration pair and tenant principal/schema provisioning scripts.

### Remaining work to acceptance

- [x] Implement durable PostgreSQL and MySQL lifecycle repository adapters with per-tenant row locks, expected-revision checks, database-clock state timestamps, immutable hash-linked events and request-hash idempotency receipts in one transaction. Runtime DB qualification remains open.
- [x] Add durable dual-control quarantine release in both SQL dialects; persist distinct requester/approver attribution, bind the approver into the special event digest, and transition only to Suspended.
- [x] Add transactional durable quota allocation for storage, users, concurrent jobs and requests-per-minute; write usage, revision, event and idempotency receipt atomically. Add DB checks binding state discriminator to the complete serde payload and append-only idempotency receipts.
- [x] Implement durable PostgreSQL and MySQL support-elevation repository adapters with actor attribution, independent approver checks, database-clock expiry, unique operation receipts, append-only grant/revoke events, and resource-scope authorization against the DB clock. Grant immutability and irreversible revocation tombstones are enforced in both dialects.
- [x] Add a durable-only lifecycle administration façade deriving the actor from a verified Platform-plane context, authorizing an explicit target tenant, and exposing create/read/transition/quota allocate/release through PostgreSQL/MySQL repository ports.
- [x] Add a dual-control quarantine-release operation: distinct verified requester/approver, durable revision fence and receipt, append-only event with both principal identities; release returns to Suspended rather than Active.
- [x] Compose and publish the durable PostgreSQL/MySQL lifecycle and elevation façades in the serving host service registry, using a separate PlatformPolicyAuthz adapter and the reserved system-tenant authority snapshot.
- [ ] Wire authenticated Platform-plane HTTP/worker ingress, platform-operator snapshot hydration and externally reachable governed lifecycle routes; implement export, tenant migration, deletion, restore, reconciliation, external side-effect idempotency and provider compensation.
- [x] Add a durable-only support-elevation administration façade requiring two independently verified Platform-plane principals, distinct request/approval capabilities, and an exact operator/approver-to-lease match.
- [ ] Wire the façade into the approval engine and production host; implement root issuance/delegation attenuation and revalidate leases under KF05 resource fences inside every protected effect transaction.
- [x] Add source-level ready-only MySQL tenant-pool enrollment from durable binding metadata with tenant-scoped SecretProvider resolution, exact account-host pinning, current-schema digest verification, and active/ready lifecycle checks on checkout.
- [x] Inject a SecretProvider into the serving host and compose explicit platform-authorized drain/migrate/enroll orchestrator methods. Staging/Production use mounted-file secrets only. Authenticated HTTP/worker ingress and invocation from a fully governed provisioning workflow remain open; define secret rotation and graceful pool replacement.
- [x] Implement source-level per-tenant MySQL migration fan-out using a dedicated schema-scoped DDL principal, a closed SHA-256 manifest shipment, durable attempt/ledger reconciliation, relation allowlisting, local tenant-anchor validation and revision-fenced ready receipt. The shipment has expanded to the v2 appointments/consents/orders slice but has not been applied to a live database.
- [ ] Expand the isolated MySQL shipment beyond the 11 v2 relations to every required tenant repository/service relation; add migration rollout/rollback and crash recovery conformance on supported live MySQL versions. Existing schemas with legacy workspace migration ledgers require operator-led reconciliation.
- [ ] Force every tenant-facing MySQL repository, worker, queue, cache, event, storage, search and replica path through the authenticated per-tenant isolation strategy. The current host registry is created empty; this work is not operationally wired.
- [x] Produce a 66-relation PostgreSQL migration-derived inventory distinguishing tenant-keyed, membership-owned, platform-only and ungranted relations. This is static source evidence only, not a live `pg_catalog` privilege audit.
- [ ] Complete a live PostgreSQL table/sequence privilege audit; prove effective grants, ownership, RLS and default privilege behavior for each production role.
- [ ] Complete tenant-aware cache, idempotency, event/job, object storage, search, audit and model/tool resource isolation with negative tests.
- [ ] Execute PostgreSQL and MySQL live adversarial integration tests, role probes, exact-host pool reuse/cancellation tests, lifecycle crash/replay tests, and provider tests.
- [ ] Run Rust 1.92.0 formatting, metadata, full check/test/Clippy/doc-test suite; restore missing `crates/build`; obtain commit-bound evidence.

**Acceptance rule:** KF10 remains NOT_ACCEPTED until all resource surfaces are inventoried, every tenant-owned resource has a documented enforced isolation contract and negative test, lifecycle/elevation operations are durable and idempotent, and both database engines pass live adversarial tests under restricted production-like principals.


### KF10 continuation — dedicated MySQL tenant migration shipment

- [x] Remove the tenant coordinator's call to the workspace/control-plane MySQL migration runner.
- [x] Add `database/tenant-migrations-mysql/manifest.toml` and the `eghil-tenant-data-plane-v2` allowlisted shipment.
- [x] Add checksum, canonical path, file count/size, unknown-file, legacy-ledger and server/account-operation checks.
- [x] Add exact tenant relation allowlisting; reject views, triggers, routines and scheduled events outside the approved tenant data-plane profile.
- [x] Persist per-version started/completed/failed attempts and reconcile attempt rows one-to-one with completed ledger rows. Failed/interrupted MySQL DDL requires manual reconciliation because DDL may auto-commit.
- [x] Copy the local tenant anchor from the control plane and require exact metadata equality before marking the schema binding ready.
- [x] Configure the host to pass only the tenant shipment directory; ready-binding enrollment verifies its digest without invoking global migrations.
- [x] Add two Rust unit tests for the checked-in shipment and system-tenant schema denial. They are authored, not executed (Rust toolchain unavailable).
- [x] Expand the manifest from the five-relation execution core to eleven relations by adding appointments/read-model, consents and orders/invoicing; bind order children to tenant-qualified parent keys.
- [ ] Migrate every tenant model runtime/route resolver to obtain `MySqlTenantPoolHandle` from the verified request context and install its bound model/read-model stores. The host-global stores now reject tenant models; handlers that have not adopted the resolver fail closed rather than falling back to the shared pool.
- [ ] Wire authenticated administrative HTTP/worker ingress and first-operator bootstrap; execute tenant DDL on live MySQL under the dedicated migrator principal.

**KF10.07 historical baseline evidence:** KF10 source guard 65/65; Python regression suite 76/76 at that increment; manifest SHA-256 matched; PostgreSQL/MySQL up-migration mirrors match; KF-00 remains blocked by the absent `crates/build` package and lockfile references (4 blockers); KF-01 remains blocked by the same missing package/target (2 blockers, 181 review warnings). Rust compile/tests and live PostgreSQL/MySQL execution remain NOT RUN. KF10 remains NOT_ACCEPTED.


### KF10.08 — tenant MySQL business-domain shipment

- [x] Advance the closed shipment to `eghil-tenant-data-plane-v2` with migration version 2.
- [x] Add tenant-local appointments and daily read-model relations with active-booking uniqueness preserved.
- [x] Add tenant-local consent rows without duplicating platform principal/membership/credential stores; mark principal IDs as opaque cross-database references.
- [x] Add orders, order_lines and invoices with composite tenant-qualified parent foreign keys.
- [x] Add exact manifest checksum, static shipment tests and migration-derived relation inventory.
- [ ] Route application model/read-model stores to authenticated per-tenant connection checkout; no raw tenant-ID-to-pool bypass is acceptable.
- [ ] Implement cross-database principal membership validation and erasure fan-out for opaque principal references.
- [ ] Execute MySQL migrations against supported MySQL 8 versions and qualify interrupted DDL/manual reconciliation.

**Increment evidence:** 65/65 KF10 static source checks; 84/84 Python tests; 64 unique MySQL migration-derived relations inventoried (11 shipped, 53 not shipped); all shipment manifest checksums match. This evidence is static only. Rust compile/tests and live MySQL/PostgreSQL qualification remain NOT RUN. KF10 remains NOT_ACCEPTED.


### KF10.09 — MySQL request-bound model/read-model data-plane adapters

- [x] Add `MySqlTenantPoolHandle`, minted only by `MySqlTenantPoolRegistry::pool_for_execution` after verified tenant context, durable active/ready binding, exact account/schema identity and effective-grant checks. The handle never exposes the underlying `MySqlPool`.
- [x] Revalidate new and idle pooled connections for exact authenticated account host, schema, schema-local effective grants and active control-plane lifecycle/binding state.
- [x] Add `MySqlTenantModelStore`, pinning every `ModelStore` query/write to the handle tenant; reject unscoped models, absent/mismatched tenant scope, tenant-key mutation, `tenant_id` increment and table-wide truncation.
- [x] Add `MySqlTenantReadModelStore`, pinning refresh/staleness/query/find to the handle tenant and denying all-tenant refresh.
- [x] Replace the raw low-level transaction return with `MySqlTenantModelTransaction`; omit caller-selectable tenant arguments, reject platform models and tenant-key mutations, and keep commit/rollback ownership inside the bound façade.
- [x] Publish a typed host resolver on `MySqlTenantPoolRegistryRef` for request code to resolve the context-bound handle.
- [x] Add Rust unit tests for pre-SQL scope refusal, immutable tenant identity, platform model rejection and global read-model refresh refusal. Tests are authored, not executed because Cargo/Rust is unavailable.
- [x] Extend the KF10 source guard to inspect handle construction, pool checkout callbacks, all `ModelStore` methods, tenant transaction facade, and read-model restrictions.
- [x] Wrap the host-global MySQL `ModelStoreRef` in `MySqlControlPlaneModelStore` and the MySQL read-model projection in `MySqlControlPlaneReadModelStore`; the model wrapper rejects tenant-scoped definitions/tenant IDs, and the read-model wrapper denies all current projections until a reviewed platform-wide allowlist exists. The shared control-plane pool cannot act as a tenant fallback. This is platform-only, not tenant route integration.
- [ ] Migrate every model runtime/route resolver to resolve the tenant-bound handle from a verified `ExecutionContext`; test every route and background handler.
- [ ] Add request-bound tenant read-replica registration and route read-only queries only to a separately verified same-tenant replica; primary-only is the current candidate behavior.
- [ ] Extend tenant binding to job, workflow, cache, idempotency, event/outbox, object storage, search, audit and analytics/query resource adapters.
- [ ] Benchmark checkout callback overhead (`identity + SHOW GRANTS + control-plane lifecycle lookup`) under realistic concurrency; document connection-acquire p50/p95/p99 and pool saturation, then optimize without weakening lifecycle fencing.
- [ ] Execute Rust 1.92 formatting/check/test/Clippy and live restricted-principal MySQL tests for all store methods, transaction commit/rollback, connection reuse, lifecycle-drain races, grant drift and cancellation.

**Increment 09 evidence:** KF10 static source guard 72/72 after context-bound model/read-model/transaction adapters and platform-only shared-pool wrappers; full Python regression suite 165/165. These are source-only tests. No Rust compiler, MySQL client or PostgreSQL client is installed in the environment, so Rust unit tests and live database qualification are NOT RUN. Tenant handlers have not yet been migrated to the new handle resolver. KF10 remains NOT_ACCEPTED.


### KF10.09 continuation — verified MySQL tenant queue facade

- [x] Add `MySqlTenantJobStore` over the shared control-plane queue; this is intentionally a row-partitioned queue service, not a tenant-schema relation.
- [x] Add `MySqlTenantJobStoreResolver`, which derives tenant identity only from `ExecutionContext::ensure_verified_tenant()` and retains the immutable `Arc<ExecutionContext>` in each issued capability.
- [x] Revalidate the host attestation on every queue operation and authorize enqueue (`jobs.tenant.enqueue`) separately from worker claim/mutations (`jobs.tenant.worker`).
- [x] Derive worker ownership from the authenticated principal ID; remove caller-selectable worker strings; reject foreign-tenant and foreign-worker claims before SQL.
- [x] Preserve the existing generation/owner/live-lease database fence for completion, renewal and failure.
- [x] Publish the resolver from the host Kernel provider as `database.mysql_tenant_jobs`.
- [x] Add source guard and Python regression coverage for context-minting, authorization and tenant pinning.
- [ ] Migrate tenant application/worker consumers to the resolver; prove no tenant path can obtain the physical `JobStore` or `JobStoreAdmin` ports.
- [ ] Bind worker identity, queue allowlist and execution attestation to the job claim broker; a verified tenant context alone does not prove worker authority.
- [ ] Complete cache, idempotency, event/outbox, object storage, search, read-replica and audit/analytics tenant adapters with request-context-bound handles.

**Increment 09 continuation evidence:** updated context-lifetime and per-operation authorization checks are present in source. The static source guard and Python regression suite are being rerun for this continuation. Rust unit tests are authored but not executed. The queue facade remains registered as a host resolver but is not yet consumed by application/worker paths. No Rust compiler or live MySQL/PostgreSQL client is available; native compilation and database behavior remain `NOT_RUN`. KF10 remains `NOT_ACCEPTED`.


### KF10.09 continuation — verified-context cache and object-storage adapters

- [x] Add `VerifiedTenantCacheResolver` and `VerifiedTenantCacheHandle`; derive tenant namespace only from a host-attested `ExecutionContext`, retain the immutable context, and expose no caller-controlled tenant parameter.
- [x] Reuse `TenantCacheShard` as the canonical `t:{tenant}:` key namespace; reject empty invalidation prefixes.
- [x] Add `VerifiedTenantStorageResolver` and `VerifiedTenantStorageHandle`; derive tenant namespace from verified context, expose no caller-selected tenant parameter, and reuse `TenantStorageShard`'s `tenant/{tenant}/` key rewrite.
- [x] Reject empty recursive-delete prefixes at the storage handle boundary.
- [x] Publish typed cache and storage tenant resolvers in the host provider graph.
- [x] Declare adapter-to-cache and adapter-to-storage dependency edges in `deps-policy.toml`; KF-01 no longer reports these new edges as blockers.
- [x] Extend KF10 static guard with checks for both wrappers and their host registrations.
- [ ] Migrate application cache and storage consumers to verified-context handles; do not expose the physical cache/storage ports to tenant modules.
- [x] Fail closed on tenant-plane graph downloads before the physical platform `StoragePort` is read; platform-plane downloads remain available.
- [x] Remove the tenant upload route's raw `DiskRegistry`/`entry.port` multipart write and rollback path; upload intake now fails closed until it resolves a verified tenant storage handle.
- [ ] Restore tenant upload/download only after trusted context ingress, resolver injection and durable quota/cleanup integration are complete; tenant file transfer is currently unavailable (HTTP 501).
- [x] Restore trusted HTTP/CLI/shell host-context issuance/verification and remove the deprecated raw `CommandBus::dispatch_handler` path from the host wrapper. `DispatchBus` pins the host signer and verifier, rechecks live principal and tenant membership, signs only builder-issued contexts, consumes the nonce through the replay guard, and calls `dispatch_handler_verified`. The graph route also rechecks principal/membership and rejects token-tenant/host-tenant mismatch before body buffering.
- [ ] Configure authenticated worker credentials and `JobClaimBroker`; the worker currently explicitly disables job execution and does not consume `MySqlTenantJobStoreResolver`.
- [ ] Migrate model/read-model routes to `MySqlTenantPoolHandle`, and finish event/outbox, idempotency, search, read replicas, audit/analytics and query/vector tenant isolation.

**Increment 09 continuation evidence:** KF10 static source guard 76/76; Python regression suite 166/166; five selected TOML manifests/policy files parsed; KF00 has 4 pre-existing blockers caused by missing `crates/build`; KF01 has 2 blockers for the same missing package and 181 review warnings. The newly introduced `adapters -> eghil-caching` and `adapters -> eghil-storage` edges are allowlisted. Rust formatting/compilation/unit tests and live PostgreSQL/MySQL execution remain `NOT_RUN` because Rust/database toolchains are unavailable. Detailed findings and exact open route paths: `docs/engineering/KF10_INCREMENT_09_QUALIFICATION.md`. KF10 remains `NOT_ACCEPTED`.


### KF10.09 continuation — tenant file-transfer route containment

- [x] Pass route `SecurityPlane` into graph download response handling.
- [x] Deny tenant-plane download before dereferencing the platform physical `StoragePort`; preserve platform-plane download behavior.
- [x] Remove raw `DiskRegistry`/`entry.port` access from tenant upload route and fail closed after authentication/tenant admission.
- [x] Reject tenant-plane graph multipart before buffering the body or reaching `ingest_multipart_mixed`; preserve platform-plane compatibility only.
- [x] Map `ERR_NOT_IMPLEMENTED` to HTTP 501 rather than generic 500.
- [x] Add Rust regression tests for tenant download refusal and `NOT_IMPLEMENTED` HTTP mapping; authored only, not run in this environment.
- [x] Extend KF10 source guard to assert dedicated tenant upload/download and graph multipart cannot fall back to unscoped physical storage.
- [ ] Restore tenant file transfer using host-attested request context, `VerifiedTenantStorageHandle`, durable tenant quota reservations and retry-safe rollback/cleanup.

**Increment evidence:** KF10 static guard 80/80; Python regression suite 166/166; six TOML files parse. These results are static-source/Python evidence only. Native Rust compilation and live storage/database qualification remain NOT RUN. Tenant upload/download and graph multipart now intentionally return 501 for tenant-plane requests until trusted ingress and scoped storage resolver integration are complete. KF10 remains NOT_ACCEPTED.


### KF10.10 — trusted execution ingress and context attestation

- [x] Add a host-owned Ed25519 `ContextIssuer` and boot-pinned `ContextVerifier`; sign only builder-origin contexts and reject guest snapshots or re-signing of an already verified context.
- [x] Load the production PKCS#8 signing key from the protected `EGHIL_SECRETS_DIR/context-attestation-ed25519.pkcs8.hex` file; development environment/fixed-key fallbacks are restricted to Dev/Test.
- [x] Validate production secret paths before fetch: regular non-symlink files, canonical containment under the secret root, bounded 1..4096-byte file size, no group/other permissions or owner execute, and a non-group/world-writable secret directory.
- [x] Require a separate PostgreSQL replay URL from `context-replay-database-url`; reject non-PostgreSQL URLs and require exactly one lowercase `sslmode=verify-full` query parameter.
- [x] Add startup replay-store validation: `session_user` and `current_user` must both be `eghil_platform`; reject read-only standby (`pg_is_in_recovery()`); transactionally exercise INSERT, expired-nonce ON CONFLICT UPDATE and DELETE under forced RLS, then roll back.
- [x] Use a separate replay pool (max 2 connections) from the ordinary application pool; production never falls back to `InMemoryContextReplayGuard`. Dev/Test logs that process-local replay is not multi-replica qualified.
- [x] Inject the verifier into the production Engine and pin the signer, principal store and membership store in `DispatchBus`.
- [x] Make `DispatchBus::dispatch` re-read active principal state and exact tenant membership itself immediately before signing. Require a tenant for Tenant-plane work; require tenantless Platform-plane context; validate membership for any tenant-bound Edge context.
- [x] Replace the host wrapper's raw handler dispatch with sign -> verify/replay -> `dispatch_handler_verified`.
- [x] Recheck principal/membership and token-bound tenant versus host tenant before graph request-body buffering; use the shared identity gate from one-shot `eghil call` and shell.
- [x] Add a direct-dispatch regression case proving an internal caller cannot bypass membership revalidation by calling `DispatchBus` without the CLI helper.
- [x] Add a focused KF10.10 static guard for protected secret loading, replay pool role/primary/update/delete checks, bounded supervised pruner lifecycle, Engine verifier injection, final DispatchBus trust boundary and worker fail-closed status.
- [ ] Close the principal/membership revocation race by checking authorization revision or membership fence inside the same transaction as every protected side effect (KF05 dependency).
- [ ] Implement key rotation with overlapping issuer keys, trust-root distribution, revocation/retirement sequence and operational rollback; current trust root is constructed from the loaded signer public key and only one key ID is active.
- [ ] Wire a production `WorkerAuthenticator` and `JobClaimBroker` with tenant-bound claim/effect context, heartbeat/lease fencing and safe retry/dead-letter behavior. Worker execution intentionally remains disabled.
- [ ] Complete functional tenant file transfer with the request-bound `VerifiedTenantStorageHandle`, durable quota reservations and retry-safe cleanup; the tenant download/upload/multipart endpoints remain 501.
- [ ] Migrate all tenant model/read-model/cache/storage/queue/outbox/event/idempotency/search/audit/analytics consumers to the verified context-bound adapters; do not expose shared physical ports to tenant handlers.
- [ ] Run Rust 1.92.0 formatting, metadata, check, test, Clippy and doc-test; run the replay migration and role checks on a live primary; run concurrent replay tests across at least two independent host processes.
- [ ] Resolve missing `crates/build`, KF00/KF01 blockers and architecture review warnings before claiming repository or production acceptance.

**Increment 10 evidence:** the focused trusted-ingress source guard reports 18/18 checks passed; the legacy KF10 static guard remains 80/80; the Python regression suite reports 169/169; six TOML manifests parse and Python `compileall` passes. KF00 remains blocked by four repository blockers; KF01 remains blocked by two architecture blockers and has 181 review warnings. Rust compilation, SQL migration execution, TLS/role behavior and multi-replica replay tests are NOT_RUN in this environment. KF10 remains NOT_ACCEPTED.


### KF11 continuation — transaction-bound replay receipts and conditional mutation CAS

- [x] Replace execution-level idempotency check-then-record with a durable reservation state machine carrying a server-minted claim token and stable SHA-256 request fingerprint.
- [x] Exclude volatile host-resolved `_bindings` from request identity while retaining server-injected `_preconditions`, so identical conditional retries retain the caller's original revision.
- [x] Make PostgreSQL execution lock and validate the exact claim before handler execution and complete the replay receipt in the same SQL transaction as domain mutations, delta/audit records and outbox rows.
- [x] Mirror the claim fence and transactional receipt completion in MySQL; tenant receipts use the authenticated tenant pool and tenant-local migration relation.
- [x] Add token-fenced reservation abandonment on failed backend execution; cleanup can delete only an exact still-reserved claim and cannot erase a completed receipt.
- [x] Add revision-bound strong ETags, strict If-Match revision parsing and registry validation for version-column identifiers.
- [x] Add `ModelRuntime::update_if_version` so the supplied revision is pinned into the atomic model-store update predicate.
- [x] Connect the appointment GET/DELETE example through revision ETag, If-Match, original-revision propagation and model-store CAS; add authored replay/stale-write Rust regression cases.
- [x] Update OpenAPI If-Match/ETag/304/412/428 contract and CORS allow/expose headers.
- [x] Reconcile MySQL tenant idempotency migration manifest checksum and relation inventory (64 relations: 12 shipped, 52 still requiring review).
- [x] Update KF11 phase report, master-plan status row and execution ledger; keep phase `NOT_ACCEPTED`.
- [ ] Move or safely split idempotency replay lookup ahead of model-binding resolution so retries of hard-deleted/unresolvable resources can still replay without leaking data across tenant/authorization boundaries.
- [ ] Audit every versioned mutation route and prove that the original `_preconditions` revision reaches database-atomic CAS; route-wide audit is not complete.
- [ ] Complete route-by-route DTO allowlist, secret-exclusion, collection-bound and schema-compatibility audit; appointment show is one migrated example only.
- [ ] Restore the missing `crates/build` workspace member/dependency; run pinned Rust formatting, metadata/check, tests, Clippy and doc tests.
- [ ] Execute real PostgreSQL/MySQL migration, role/schema-isolation, two-process idempotency race, claim-expiry, crash-injection and lost-commit-ack tests.
- [ ] Execute mounted HTTP/1.1 and HTTP/2 proxy tests plus parser fuzz/property suites for paths, queries, headers, framing, ETags, JSON, validation, pagination and multipart.
- [ ] Complete KF10 tenant authority prerequisites; 52 MySQL tenant relations require review and tenant lifecycle/elevation persistence remains open.

**KF11 continuation evidence:** Python regression suite 84/84; KF11 source guard 26/26; KF10 tenant guard 80/80; KF10.10 focused guard 18/18; Python compileall PASS; MySQL relation inventory 64 total / 12 shipped / 52 requiring review. These are source/static/Python results only. No Rust compile or tests, live PostgreSQL/MySQL behavior, mounted HTTP/proxy tests, or fuzz campaigns have been run. KF11 remains `NOT_ACCEPTED`.

### KF12 — infrastructure capability contracts and adapter ecosystem

- [x] Upgrade all 14 external-provider manifests to schema v2 with explicit operation-level consistency, ordering, durability, idempotency, cancellation, timeout, retry-safety and failure-mode declarations; require an explicit default operation contract. Add a separate schema-v2 process-local memory-storage reference manifest with volatile semantics.
- [x] Add strict Draft 2020-12 capability manifest schema and retain the legacy v1 parser compatibility path.
- [x] Add typed contract validation for retry/idempotency/unknown-outcome semantic consistency and bounded operation deadlines.
- [x] Add explicit adapter lifecycle controller with separate configure/start/readiness/health/drain/close boundaries, finite deadlines and failed-start drain-before-close invariant.
- [x] Add a shared `AdapterOperationRuntime` that validates schema v2, verifies the lifecycle-controller deadlines match the same manifest, delegates lifecycle transitions, and refuses operations before `Ready`.
- [x] Add atomic operation admission leases shared with drain/close; drain closes admission before waiting for accepted operations under one manifest drain deadline.
- [x] Make direct close drain admitted operations and provider resources before close; allow a cancelled `Draining` lifecycle attempt to resume through an idempotent provider drain. Add shutdown-race regression tests; Rust tests authored, NOT_RUN.
- [x] Compose each operation's declared semantics with one end-to-end caller/manifest deadline, per-attempt bulkhead and breaker permits, shared retry budget, retry safety and explicit ambiguous-outcome reconciliation hand-off.
- [x] Add cancellation-safe breaker permit cleanup (including half-open probe release), bounded idempotency-key validation/redacted attempt context, and low-cardinality runtime observer events.
- [x] Add ten authored Rust runtime regression cases for readiness gating, safe retry, ambiguous writes, required keys, shared retry budget, end-to-end deadlines, reconciliation hand-off, final-attempt ambiguous reconciliation, cancellation guard and redacted attempt context. Native execution remains NOT_RUN.
- [x] Add six runtime-integration fixtures and a final-attempt ambiguous-reconciliation fixture to the provider-independent catalogue; the initial continuation brought the catalogue to 19 cases, all still NOT_RUN.
- [x] Extend KF12 source guard to assert the managed runtime boundary and integration invariants.
- [x] Add operation-aware retry decisions, manifest-derived retry/breaker/bulkhead constructors, strict process-local sliding-window retry budget, single-probe/epoch-fenced circuit breaker and fail-fast bulkhead.
- [x] Add credential generation leases with readiness-before-swap, bounded overlap, use-time expiry/revocation and redacted diagnostics.
- [x] Generate versioned source-declaration capability matrix; use `declared_capabilities` and keep provider/native/adversarial/shutdown qualification `NOT_RUN`.
- [x] Add 23 shared provider-independent fixture definitions (including two shutdown-race and two host-supervision cases) and a 223-row operation/failure-mode matrix; do not mark fixtures as executed.
- [x] Add machine-readable acceptance contract, KF12 static guard and regression tests; update the master plan and execution ledger.
- [ ] Restore the missing `crates/build` workspace member and execute Rust 1.92.0 format, metadata/check, tests, Clippy and doc tests.
- [ ] Execute all shared contract fixtures against each supported adapter/provider mode and attach immutable run evidence.
- [ ] Execute outage, throttling, partial response, timeout, TLS, credential-expiry, connection-reset, duplicate/delayed delivery and unknown-outcome adversarial tests.
- [x] Add `AdapterHostSupervisor` for unique runtime registration, ordered startup, reverse-order partial-start rollback and reverse-order shutdown; wire the first concrete `ManagedInMemoryBlobStore` adapter through one long-lived runtime. Add 20 Rust test cases total across runtime (13), host supervisor (3) and managed storage (4); all remain authored / NOT_RUN.
- [ ] Wire `AdapterOperationRuntime` into the remaining external provider factories and host compositions; the remaining `adapters/*` folders are manifest-only and infrastructure adapters are simulations.
- [ ] Attach a production `AdapterRuntimeObserver` and verify low-cardinality metrics/traces without blocking the operation path.
- [ ] Integrate credential-rotation and SecretProvider refresh into each provider connection/pool lifecycle; the generation registry remains a primitive.
- [ ] Run shutdown-under-load and prove that accepted work drains while durable outbox/queue intent is retained.
- [ ] Qualify retry-budget behavior across replicas and live credential/pool rotation against SecretProvider events.
- [ ] Close KF10 and KF11 predecessor acceptance blockers before production qualification.

**KF12 initial managed-runtime increment (historical evidence, superseded by later continuations):** 14/14 adapter manifests validate against strict Draft 2020-12 schema v2; 54 operation entries (14 explicit defaults + 40 named operations); initial provider-independent fixture catalogue had 19 cases; the first runtime guard was 38/38. Later ambiguity-ordering, error-redaction and shutdown continuations expanded the current catalogue and guard. Do not use these historical counts as the current phase evidence.


**KF12 runtime continuation (2026-11-23):** Retry policy now prioritizes ambiguous-outcome reconciliation ahead of retry attempt/budget exhaustion and does not require the provider error to be retryable before emitting a reconciliation hand-off. A regression case covers a final-attempt ambiguous write under a single-attempt policy. Native Rust execution remains `NOT_RUN`; the continuation must not be treated as a new test pass until the Rust workspace is buildable.

**KF12 runtime continuation evidence:** source review found that retry exhaustion could suppress an ambiguous-outcome reconciliation hand-off. `RetryPolicy::decide` now evaluates ambiguity before retryability, attempt count and retry budget. A final-attempt, non-retryable-but-ambiguous write regression and a matching provider-independent fixture were added; fixture count is now 19 and remains `NOT_RUN`. This Rust change and its eleven Rust tests are authored but cannot be compiled/executed in this environment.

**KF12 runtime diagnostic-hardening continuation (2026-11-23):** Replaced derived `Debug` for operation failure/execution error with explicit redacted projections, and changed `Display` to expose stable error categories rather than upstream diagnostic/message text. This prevents `AppError` internal provider diagnostics from leaking through generic formatting. A canary regression test and fixture assertions were added. Eleven Rust runtime unit tests are now authored; native execution remains `NOT_RUN`.


**KF12 managed-runtime shutdown continuation (2026-11-23):** Source review identified a time-of-check/time-of-use race in the previous lifecycle gate: an operation could observe `Ready` while drain began concurrently, and lifecycle drain had no count of accepted runtime operations. `AdapterOperationRuntime` now uses an atomic admission mutex plus RAII in-flight leases; configure/start/health/drain/close are serialized; drain closes admission and waits for all accepted operations under the manifest drain deadline before provider drain; close enforces drain-before-close even when called directly. A cancelled lifecycle drain can resume from `Draining`, with an explicit idempotent-resume contract for provider implementations. Two shutdown fixtures and two Rust concurrency tests were added (13 total authored Rust runtime tests); fixtures and Rust tests remain `NOT_RUN`. Native Rust/provider and durable-intent qualification remain open.


**KF12 latest managed-runtime shutdown evidence (superseded by host/reference-adapter continuation, 2026-11-23):** Atomic operation admission and drain/close coordination are implemented in `platform/eghil-adapter-kit/src/runtime.rs`. The admission decision and drain closure share a mutex; operation leases are RAII-released; lifecycle transitions serialize; drain/close stop new work and await accepted work under the manifest deadline. At that earlier checkpoint the source guard was 39/39, the scripts Python suite was 181/181 as reported by that run, 14 manifests passed schema validation, 21 fixtures and 13 Rust runtime tests were authored. These are historical checkpoint figures, not the current evidence. No native Rust or live provider qualification is claimed. KF12 remains `IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`.


**KF12 host/reference-adapter continuation (2026-11-23):** Added `AdapterHostSupervisor` in `platform/eghil-adapter-kit/src/host.rs`: it registers unique constructed runtimes, starts in registration order, rolls back the failing/previous runtimes in reverse order, and performs reverse-order shutdown while continuing across close failures. Added `adapters/eghil-storage-memory/adapter.toml` and `ManagedInMemoryBlobStore` in `crates/adapters/src/storage/managed.rs`; this uses one long-lived `AdapterOperationRuntime` for put/get/delete and enforces declared key/object byte limits. The adapter is explicitly process-local/volatile and single-tenant-instance-only; it is not persistent local storage or a production cloud client. The `adapters` crate now depends on adapter-kit/foundation in its default feature set. Current evidence: KF12 guard 42/42; `scripts/tests` Python suite 88/88; Draft 2020-12 schemas 15/15; 23 shared fixtures and 223 failure-mode rows remain `NOT_RUN`; 20 Rust test cases are authored but not compiled/executed. KF10 static 80/80, KF10.10 18/18, KF11 ingress 26/26. Native Rust, external providers, live credentials, and shutdown-under-load remain unqualified. KF12 remains `IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`.

## KF13 — Durable events, outbox/inbox, jobs, schedulers, workflows and sagas

**Current disposition (2026-11-24): `IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`.** Continuation 02 was implemented against `EGHIL-KF13-DURABLE-ASYNC-EXECUTION-CANDIDATE.zip`. This status distinguishes existing durable workflow primitives from the missing recovery-store implementation, scheduler persistence and worker-host integration. No Rust compilation or live database qualification is claimed.

### Delivered source — local job-intent outbox handoff and business-producer path

- [x] Add exact-topic and exact-topic-indeterminate claim ports for `eghil.jobs.enqueue`; unsupported adapters fail closed.
- [x] Exclude the local job-intent topic from generic broker delivery and generic indeterminate reconciliation claims in the in-memory, PostgreSQL and MySQL outbox stores.
- [x] Add versioned `eghil.jobs.enqueue.v1` envelope, stable job UUID/idempotency key, strict payload shape checks, tenant consistency validation and fresh-pending-state validation.
- [x] Add shared `JobIntentPublisher` and `JobOutboxHandoffPump`; move the publisher into `crates/adapters/src/job_intent.rs` for reusable application producer access.
- [x] Run synchronous job-store insert/read-back operations on Tokio's blocking pool; acknowledge only after durable job presence; reconcile uncertain inserts by stable UUID and immutable enqueue identity.
- [x] Reconcile expired `Indeterminate` intents before retrying insertion; use token-fenced ack/retry/dead-letter/indeterminate transitions and bounded retry/backoff.
- [x] Register `jobs.intent_publisher` through the worker host service registry; use the same selected PostgreSQL/MySQL outbox adapter for publication and handoff.
- [x] Migrate the notification business producer to the canonical async publisher; remove its direct `JobStore::enqueue` path, await both queued dispatch paths, and preserve tenant/origin metadata on the queued job.
- [x] Replace scheduler's direct synchronous `JobStore::enqueue` callback with `SchedulerRunner::tick_async` and canonical `JobIntentPublisher` publication.

### Delivered source — ordered inbox and scheduler lifecycle

- [x] Add per-consumer, tenant-qualified, aggregate cursor sequencing for PostgreSQL and MySQL; lock cursor and atomically commit sequence advancement with inbox dedupe and handler effects.
- [x] Bind aggregate type, aggregate ID, sequence and payload bytes into a domain-separated ordered-event digest; altered ordering metadata under a reused event UUID is a conflicting duplicate.
- [x] Reject sequence gaps/stale events fail-closed; roll back cursor, inbox marker and transactional handler effects together.
- [x] Add reversible PostgreSQL/MySQL migration pair, authoritative manifest entry and SQLx mirror migration files.
- [x] Add environment-gated ordered-inbox integration tests for both dialects (authored, NOT_RUN).
- [x] Add environment-gated database job-state-machine regression tests for both dialects: claim, heartbeat, lease expiry/reclaim, claim-generation fencing, attempt exhaustion, hard deadline and terminal status (authored, NOT_RUN).
- [x] Replace scheduler's unconditional shutdown abort with an explicit watch-channel shutdown signal, current-tick completion attempt and bounded task join; retain abort only as a logged timeout fallback.
- [x] Add KF13 static checks for ordered inbox, producer migration, scheduler routing and cooperative shutdown.

### Current evidence

- KF13 source guard: **22/22 PASS** (source-static only).
- Targeted KF13 Python tests: **10/10 PASS**.
- KF08 migration/persistence gate: **38/38 PASS** (includes new paired-migration mirror consistency).
- Full `scripts/tests` Python suite: **195/195 PASS**. Four stale KF12 count expectations were reconciled to actual source counts (15 adapter manifests, 223 matrix rows, 23 fixtures); no native/runtime status was altered.
- Ordered inbox PostgreSQL/MySQL tests: 2 authored, **NOT_RUN**.
- Job-state-machine PostgreSQL/MySQL tests: 2 authored, **NOT_RUN**.
- Scheduler async Rust regression: authored, **NOT_RUN**.
- Native Rust format/metadata/check/test/Clippy/doc tests: **NOT_RUN** (`cargo`, `rustc`, `rustfmt` unavailable; `crates/build` missing).
- Live PostgreSQL/MySQL, multi-process crash/replay and failover tests: **NOT_RUN**.

### Existing KF13.05 / KF13.06 source inventory

- KF13.05 has PostgreSQL/MySQL immutable workflow definition registry, workflow repository and checkpoint-store implementations. Definitions are scoped by workflow ID/version and digest; instances pin exact references; step completion commits checkpoint and event/wake-up state transactionally. Remaining work is native/live restart, replay, mixed-version, digest and checkpoint qualification.
- KF13.06 has PostgreSQL/MySQL compensation-ledger methods and a version-pinned `WorkflowCompensationRunner`. The runner relies on reverse-ordinal pending records, stable `EffectId` provider idempotency, an independent per-step retry policy, and a separate non-replay reconciliation path for uncertain outcomes. The worker host does not yet compose/supervise this runner as an active durable loop; resource-specific KF05 fences must be applied by business handlers in the same transaction as protected mutations; saga finalization and crash recovery still need qualification.

### Unfinished acceptance work

- [ ] **KF13.01 blocker:** implement PostgreSQL and MySQL `WorkflowRecoveryOperationCommitStore` atomically across action/execution/resource fences, domain mutation, workflow event, KF04 outbox and recovery audit chain; close KF06 recovery/host prerequisites.
- [ ] **KF13.02:** run live PG/MySQL ordered inbox transaction, concurrency, gap/reorder, duplicate, tenant-isolation and crash/replay tests; verify each business producer's aggregate sequence authority.
- [ ] **KF13.03:** execute full DB-clock job state-machine matrix on both drivers, including claim races, lease heartbeat/expiry, cancellation/kill, defer, retry/backoff, deadlines, exhaustion, poison jobs and crash recovery.
- [ ] **KF13.04 major gap:** add durable scheduler definition/version/occurrence stores, stable occurrence IDs and uniqueness, durable cursor/next-fire state, transactional occurrence-to-outbox handoff, misfire and DST policy, and cross-process leader/schedule fencing. Current registry and last-fired state remain process-local; async publisher routing alone does not give exactly-once scheduling.
- [ ] **KF13.05:** qualify immutable version pinning, stable step IDs and checkpoint continuity under restart, mixed deployments, handler mismatch, malformed snapshots, schema compatibility and cross-driver recovery.
- [ ] **KF13.06:** compose compensation registry/runner into worker host, supervise and finalize sagas after all compensations, apply resource-scoped KF05 fencing in business handlers, and qualify indeterminate resolution/crash recovery on both drivers.
- [ ] **KF13.07:** supervise all event/job/scheduler/workflow/saga loops with readiness/liveness, restart policy, heartbeat, bounded concurrency/backpressure, cancellation, drain and crash/lease recovery. Scheduler cooperative shutdown is only one slice.
- [ ] Restore/reconcile the missing `crates/build` workspace member and execute Rust 1.92.0 format, metadata/check, tests, Clippy and doc tests.
- [ ] Run live PostgreSQL/MySQL migrations, RLS/tenant isolation, transaction/lock races, crash injection, duplicate/reorder/replay, failover and at least two-process recovery tests.
- [ ] Resolve KF10/KF11 predecessor acceptance gates.

See `docs/engineering/KF13_CONTINUATION_01_LOCAL_JOB_OUTBOX_HANDOFF.md`, `docs/engineering/KF13_CONTINUATION_02_ORDERED_INBOX_PRODUCER_AND_QUALIFICATION.md` and `docs/engineering/KF13_SCOPE_RECONCILIATION.md`. Continuation 02 supersedes continuation 01's statements that no business producer is migrated, scheduler bypasses the intent publisher, and ordered sequencing is absent; it does not supersede the open acceptance gates above.

### KF13 full implementation continuation — 13.01 through 13.07 (2026-11-24)

The continuation-02 source checkpoint above is historical and is superseded by this continuation for implementation inventory. **Release state remains `IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`.**

- [x] **KF13.01 source implementation:** PostgreSQL/MySQL `WorkflowRecoveryOperationCommitStore`; stable command digest; dual execution/resource fencing; projection/attempt/checkpoint + workflow event + KF04 outbox + append-only recovery audit + execution/attempt terminalization + idempotent receipt committed within one SQL transaction; receipt lookup and authenticated lost-ack reconciliation; recovery storage ports registered with worker modules.
- [x] **KF13.02 source implementation:** ordered aggregate inbox cursor and transactional dedupe/sequence in both SQL drivers; stable digest binds aggregate identity and sequence; notification business producer uses canonical job-intent publication.
- [x] **KF13.03 test authoring:** PostgreSQL/MySQL environment-gated job state-machine regression matrix for claim/heartbeat/expiry/reclaim/fencing/attempt exhaustion/deadline/terminal state.
- [x] **KF13.04 source implementation:** persistent SQL schedule definitions/revisions and uniquely keyed occurrences; deterministic job identities; DB-time claims, lease token/fence epoch; bounded Skip/FireOnce/CatchUp misfire policies; worker host durable-store selection and canonical job-intent publication.
- [x] **KF13.05 test authoring:** version-pinned workflow and durable checkpoint restart/reconstruction tests for PostgreSQL/MySQL.
- [x] **KF13.06 source integration:** SQL compensation-work discovery and supervised worker-host compensation runner/registry.
- [x] **KF13.07 source integration:** capped-backoff supervised restart boundary applied to scheduler, outbox, job-intent handoff, workflow wake-up, dispatcher and saga loops, with cooperative shutdown and bounded drains.
- [x] Restore `crates/build` package sources and workspace API surfaces; process tracing remains explicitly `NOT_RUN` until a qualified OS observer exists.

**Still not accepted:** Cargo/rustc/rustfmt unavailable; Rust compilation/format/tests/Clippy/doc tests `NOT_RUN`; live PostgreSQL/MySQL migrations, RLS, concurrency and crash/replay tests `NOT_RUN`; cross-process scheduler and recovery chaos/failover `NOT_RUN`; application-owned schedule definitions must be registered through the thread-safe `jobs.schedule_registry`; recovery/compensation handler and provider-authority bindings, active recovery operation heartbeat/cancellation, performance/SLO/security review, and KF10/KF11 predecessor acceptance remain open. The scheduler's occurrence claim and job-intent publication are replay-safe through stable IDs but are not one cross-store atomic transaction. See `docs/engineering/KF13_FULL_13_01_TO_13_07_IMPLEMENTATION.md`.


## KF-15 — Release trust, installation and channel governance

**State: source implementation candidate; not production accepted.** KF15.01–KF15.07 source paths are consolidated in `crates/release`, `platform/eghil-integrity`, `platform/eghil-deployment`, `xtask`, `install/` and `specs/release/`.

Latest source hardening:
- Signed installer manifests are strictly parsed before archive URLs/digests are trusted; detached manifest and provenance signatures are required by the shipped installers. The in-toto/SLSA gate validates predicate metadata and the exact subject set for all supported platform archives.
- Promotion approval signatures bind the immutable request digest, actor, role, key and approval timestamp. Both orchestration and the file-backed channel CAS store reject skipped channel sequence values and sequence overflow.
- SHA-256 strings are canonical lowercase hex across release manifests, build provenance, SBOM scanner reports, TUF metadata, channel promotion and uninstall ownership/journals.
- SBOM scanner evidence is signed and tied to the exact SBOM bytes; scanner execution itself is not performed by the source verifier.

**Open acceptance gates:** Cargo/Rust formatting, compilation, Clippy and native tests; `cargo xtask` signed installer integration; real KMS/HSM signing and key rotation; actual Trivy/Grype scanner runs with current vulnerability DB; Windows/Linux least-privilege install, upgrade, rollback and uninstall crash-injection; handle-relative no-follow privileged deletion; distributed transactional channel/TUF state where multi-host use is required; object-lock/WORM evidence retention. Do not promote KF15 to ACCEPTED until these gates have signed evidence.
