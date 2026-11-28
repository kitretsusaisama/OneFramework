# KF06 CONT-03 — Durable PostgreSQL/MySQL Persistence

**Status:** All declared CONT-03 storage ports have source implementations for PostgreSQL and MySQL. Native Rust, PostgreSQL and MySQL execution have not been run in this environment.

## Scope delivered in this source increment

The CONT-03 migration set creates paired schema for:

- immutable versioned workflow definition manifests;
- workflow instance snapshots with optimistic instance versions and run generations;
- append-only event history with per-instance sequence and scoped event identity;
- durable wake-up queue rows;
- database-clock execution lease rows with monotonic fencing generation;
- step-attempt intent rows with stable effect identity and request digest;
- checkpoint rows with output digest and serialized canonical checkpoint;
- compensation plan/outcome rows;
- approval gate and decision rows;
- durable timer rows with lease/fence columns.

PostgreSQL enables RLS on every workflow ledger table and uses the `kelson_current_tenant()` tenant predicate with the `kelson_platform` service role. The adapter also binds explicit `scope_kind` and `tenant_scope_id` filters. Migration-time triggers reject UPDATE of immutable definition versions and event history; application runtime roles are explicitly limited to SELECT/INSERT on those two ledgers. This assumes `database/roles.sql` has provisioned `kelson_platform` and `kelson_tenant` before the migration runs. MySQL 8.0.16+ uses BINARY(16) UUIDs, InnoDB and mandatory `WorkflowAccessScope` predicates because MySQL does not provide native RLS (the minimum version matters because this schema relies on enforced CHECK constraints). Database triggers reject direct UPDATE/DELETE against definition versions and event history; InnoDB foreign-key cascades remain the tenant/instance purge path. Shared-credential MySQL deployments must not expose the pool outside these fixed-scope adapters; stronger isolation requires separate database credentials/schemas or a database proxy that enforces tenant identity.

## Implemented adapter ports

Both `PgWorkflowStorage` and `MySqlWorkflowStorage` currently implement:

- `WorkflowDefinitionRegistry`: validate, canonicalize, register immutable definition version and reject a changed digest; exact reference lookup rechecks the manifest digest.
- `WorkflowRepository`: atomic create (instance + initial event + optional wake-up/timer), get, optimistic transition (instance CAS + event + wake-up + optional gate/timer), atomic step completion (attempt finalization + checkpoint + instance version/cursor + event + wake-up + optional gate/timer), and begin-compensation (state transition + complete bounded plan + event + wake-up).
- `WorkflowExecutionLeaseStore`: DB-clock acquire/renew/release with exact lease/owner/fence predicates. A live lease blocks successor allocation; expired leases increment the durable generation.
- `StepAttemptStore`: durable intent, stable effect/request digest conflict detection and attempt read.
- `WorkflowCheckpointStore`: bounded reads in manifest step ordinal order.
- `WorkflowEventStore`: bounded append-only sequence reads.
- `CompensationStore`: idempotent intent persistence, fenced atomic outcome/event/wake-up commit, and reverse-order pending reads.
- `ApprovalStore`: persisted policy-version check, gate row locking, distinct-principal enforcement, idempotent decisions, quorum tally and atomic instance transition/event/wake-up. A rejected decision fails the workflow; an incomplete quorum remains `WaitingForApproval`; a satisfied quorum moves to `Resuming`. The adapter rejects caller-selected state values that disagree with persisted policy tally.
- `TimerStore`: database-clock due claim with `SKIP LOCKED`, lease generation increment, exact owner/lease/fence renewal, atomic fired/event/wakeup completion, persisted fired-event identity for safe retry after commit-response loss, and idempotent cancellation. Timer claim scans retire timers from superseded runs and terminal instances; completion also rejects scope or run-generation mismatches. A replay after uncertain commit returns success only when the stored fired event ID exactly matches the supplied completion event ID; a different event identity conflicts.

Approval and timer records are scheduled/created inside the same repository transactions as their associated workflow transition. Both engine adapters now implement all port traits declared for CONT-03; application-level dispatcher integration remains CONT-04.

## Transaction and consistency rules

1. Every write uses a bounded SQL transaction and scope-qualified key predicates.
2. State transitions lock the instance row and compare the caller's `InstanceVersion` and expected state before mutation.
3. Step completion locks and verifies the exact execution lease (`lease_id`, owner and fence) against database time before touching the attempt, checkpoint, instance, event or wake-up.
4. The attempt intent must match instance, run generation, step and effect identity. Reusing an effect identity with a different normalized request digest is an idempotency conflict.
5. Successful step output is persisted as a checkpoint in the same transaction as instance cursor/state, event and wake-up.
6. Compensation plans are persisted in reverse dependency order before dispatch; outcomes are persisted with their event and wake-up under the exact current lease.
7. Event sequence allocation occurs while holding the instance row lock, serializing concurrent instance commits.
8. Lease expiry and timestamps are calculated by PostgreSQL `clock_timestamp()` or MySQL `UTC_TIMESTAMP(6)`, never caller clocks.

## Known limitations and qualification blockers

- Cross-adapter reusable conformance fixtures remain open.
- The source migrations now install PostgreSQL runtime privilege restrictions/triggers and MySQL immutable-history triggers. These DDL controls still require live privilege tests (including attempted UPDATE/DELETE and tenant/instance cascade purge) before release.
- The app-facing dispatcher/handler registry integration remains CONT-04.
- No Rust toolchain is installed in the current environment; `cargo test`, `cargo fmt` and Clippy were not run.
- No PostgreSQL or MySQL endpoint is configured; migration execution, RLS tests, lock contention, failover and query-plan review were not run.
- The repository root workspace references `crates/build`, which is absent from the supplied source tree. That existing workspace blocker is not silently patched here.

## Security notes

- Platform and tenant scope use distinct `scope_kind` values and tenant-scope keys; platform scope reserves the nil UUID only as a uniqueness namespace.
- PostgreSQL RLS is defense in depth, not a reason to omit adapter predicates.
- MySQL has no native RLS. A platform-scoped adapter is a privileged service component and must never be injected into tenant request handlers.
- JSON payloads must be subject to workflow payload bounds before reaching the adapter. Production deployments must add column-level payload encryption/redaction according to the application's data classification policy.
- SQL errors are mapped to the typed adapter error boundary; no payload body is included in error strings.

## Required next work

1. Add deterministic cross-adapter conformance fixtures and hostile tenant tests.
2. Run native feature matrix and resolve the inherited missing `crates/build` workspace member.
3. Execute both migration runners including rollback/reapply.
4. Run live DB race tests, EXPLAIN review, lock-order/contention tests and failover drills.
