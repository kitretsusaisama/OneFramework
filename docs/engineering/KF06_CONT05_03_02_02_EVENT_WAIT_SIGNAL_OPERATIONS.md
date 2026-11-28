# KF06 CONT-05-03-02-02 — Durable event waits and signal matching

**Status:** source implementation candidate; Rust/native and live-runtime qualification not run
**Baseline:** KF06 CONT-05-03-02-01
**Scope:** authenticated one-shot event-wait registration, scoped durable signal inbox, signal-before-wait and signal-after-wait matching, timeout races, suspension semantics, bounded signal retention, append-only events and atomic KF04 wake-ups.

## 1. Design boundary

This increment adds a durable one-shot wait ledger and a scoped signal inbox to the existing KF06 workflow runtime. It does not create another broker publisher or replace KF04. A successful signal match writes the signal receipt, wait state, append-only workflow event and KF04 wake-up in one database transaction. KF04 remains the only broker relay.

`WorkflowEventWaitService` is an application service. A production host must construct it with the correct `WorkflowEventWaitStore` and an authoritative `WorkflowSignalAuthorizer`, derive `AuthenticatedWorkflowActor` only from its verified authentication boundary, and run bounded signal-retention housekeeping. This source increment does not wire a production HTTP endpoint, auth provider or recurring housekeeping loop into `keel-host-worker`.

## 2. Contracts and identity

- A wait is identified by `(scope, instance_id, run_generation, wait_id)`. Its event type and correlation key are immutable. The wait registration is authorized by the exact current workflow execution lease, including lease ID, owner ID and fence generation.
- The database derives `expires_at` from its own clock plus bounded `timeout_after_ms`. Callers cannot submit an absolute wait expiry.
- A signal is identified by `(scope, signal_id)`. Its immutable content includes instance, run generation, event type, correlation key, authenticated producer principal, payload, payload digest and retention duration.
- The service derives workflow scope and producer principal from `AuthenticatedWorkflowActor`. Those fields are not accepted from `WorkflowSignalRequest`.
- `WorkflowSignalAuthorizer` must authorize the actor against the exact target scope, instance, run generation, event type and correlation key before the store is called. Authorization is repeated on exact idempotent retries, so a producer whose access was revoked cannot use a duplicate-ID response to retrieve the stored signal receipt.
- Reusing a signal ID with changed content returns `IdempotencyConflict`. Reusing a wait ID with changed content or a different registration lease also returns `IdempotencyConflict`.
- Event correlation keys are bounded to 256 UTF-8 bytes and reject empty/whitespace-only or ASCII-control content. Signal payloads are bounded below the workflow event payload ceiling to leave room for the immutable event envelope. A canonical content digest is verified on every receipt read/update path.

## 3. Matching semantics

The workflow-instance row is the serialization point for registration, signal acceptance, timer timeout and workflow state changes. Both database adapters use the same global order where these paths overlap:

`workflow instance -> timeout timer -> event wait -> signal receipt -> event/wakeup`

Wait registration also validates and locks the exact execution-lease row before locking the instance:

`execution lease -> workflow instance -> pending signal / wait / timer -> event/wakeup`

The two operations therefore serialize on the instance. A signal that arrives first is buffered as `Pending`; a later wait registration consumes the earliest unexpired matching signal in deterministic `(received_at, signal_id)` order. A signal that arrives after registration matches the active wait directly. In either case the signal is one-shot and matched provenance stores the signal ID, digest and matched time.

A candidate wait is discoverable without locking its row while the workflow instance is held. Signal acceptance then locks the timeout timer before it locks/re-reads the wait. This matches timer completion's `instance -> timer -> wait` order and avoids a timer/wait inversion deadlock. The adapter verifies that the referenced timer exists before it mutates the wait.

Only `status='waiting'` rows with `expires_at > database_now` are eligible. If the signal observes an already-expired wait, timeout wins for that wait; the signal is buffered if its own retention window is still live and may match a later wait in the same run generation. No event-wait match is inferred from an application-node clock.

## 4. Suspension, timeout and terminal behavior

- If a signal matches while the workflow is `Suspended`, the wait becomes `MatchedSuspended` and the signal becomes `Matched`. The match event is appended, but no wake-up is published and the workflow remains suspended.
- The explicit `Suspended -> Resuming` state transition changes `MatchedSuspended` to `Matched` and inserts the deterministic wake-up in the same transaction. This prevents a signal from silently resuming a deliberately suspended workflow.
- A signal match cancels its timeout timer in the same transaction, using the timer ID stored by the wait. A stale timer claim cannot complete after the wait has been matched because it must revalidate the exact timer and wait states.
- An `event_wait.timeout` timer completion validates the active wait ID, run generation and exact timer identity before changing `Waiting -> TimedOut`, transitioning the workflow to `Resuming`, appending the timeout event and inserting its wake-up atomically.
- Terminal workflow transitions cancel active waits and expire unmatched buffered signals in the same state-transition transaction. Already-matched signal receipts remain provenance and are not rewritten to `Expired`.
- `expire_due_signals(scope, limit)` is bounded and uses `SKIP LOCKED`; it expires only unmatched pending receipts whose database-clock retention window elapsed. Matched receipts remain available as provenance subject to the repository's separate retention/erasure policy.

## 5. Persistence and isolation

Migration `20261121000010_kf06_event_wait_signals` creates `platform_workflow_event_waits` and `platform_workflow_signals` and is registered as a reversible PostgreSQL/MySQL pair. Root migration copies are included for the existing migration discovery conventions.

PostgreSQL tables use RLS. Tenant transactions must set `kelson.tenant_id` transaction-locally; platform operations require the configured platform authority. MySQL has no native RLS equivalent in this implementation. MySQL construction therefore requires a fixed `WorkflowAccessScope`, and every statement carries `scope_kind` and `tenant_scope_id`; this is defense in depth, not a hostile-tenant boundary against a shared credential that can bypass the adapter.

Signal inbox payload is bounded JSON. It must not be used as a general file store or as a place for credentials, unrestricted PHI/PII or raw secrets. Producer authentication/authorization and payload schema validation remain host/application policy responsibilities.

## 6. Operational requirements

- Wire a concrete `WorkflowSignalAuthorizer` backed by the same authoritative policy system used by the host. Fail closed on authorizer errors and unknown producer identity.
- Do not expose a public signal endpoint until rate limits, replay policy, payload schema validation, audit redaction and producer permissions have been defined.
- Run `expire_due_signals` on a bounded cadence with a per-scope page limit; monitor pending-signal age, expired count, duplicate-ID conflicts and housekeeping lag.
- Keep wait timeout and signal retention within the configured maximum workflow runtime. Do not extend retention or deadlines on duplicate delivery.
- Preserve migration order: install v10 before enabling the service; apply and test both clean-install and upgrade paths; retain rollback evidence before production rollout.
- Keep timer worker, deadline sweeper and signal expiry housekeeping under a supervised host lifecycle with bounded concurrency, cancellation, readiness and shutdown. This service code alone does not provide a production host loop.

## 7. Explicit exclusions and non-claims

- No production HTTP/controller adapter, identity provider integration or deployed `WorkflowSignalAuthorizer` is included.
- No production host-loop, health/readiness, metrics exporter, dashboard or alert rule is wired by this increment.
- Rust compilation, Clippy, Tokio unit tests, live PostgreSQL/MySQL migrations and race tests, multi-process chaos, DB failover and performance benchmarks are not claimed.
- The database transaction makes the workflow event and KF04 wake-up intent atomic. It does not make arbitrary external side effects exactly once.
- A source guard verifies source markers and repository structure only; it does not prove Rust type-checking, SQL validity or database concurrency semantics.
