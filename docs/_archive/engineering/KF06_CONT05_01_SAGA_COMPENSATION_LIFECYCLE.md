# KF06 CONT-05-01 — Durable compensation lifecycle

## Scope

This increment hardens the durable compensation ledger introduced in CONT-03. It does **not** claim the full saga runtime, resource-side fencing integration, approval operations, timer sweeps, operator repair, or production qualification is complete.

## Source changes

- Added `CompensationStartCommit`, binding scope, instance, run generation, compensation step, effect identity, current workflow lease, event identity and bounded event payload.
- Replaced the unsafe unleased `record_intent` port with `CompensationStore::mark_running`.
- `mark_running` checks the database-authoritative execution lease, verifies the instance remains in `Compensating` for the exact run generation, verifies the intent/effect identity, and enforces all earlier reverse ordinals are already successful.
- The `Intent`/`RetryableFailure` to `Running` transition, attempt increment, lifecycle event and record payload are committed in one transaction for PostgreSQL and MySQL.
- Attempts are counted at the durable start boundary, not on outcome commit.
- Outcome commit is allowed only for a `Running` record and uses the same lock order (`lease -> instance -> compensation row`) as start.
- Outcome event IDs are bound to a digest of the semantic event/outcome payload, making identical uncertain-commit retries idempotent and conflicting reuses explicit.
- Only `Intent` and `RetryableFailure` records are exposed through `list_pending`; `Running`, `PermanentFailure` and `Indeterminate` records are exposed separately through `list_reconciliation` and are never blindly re-executed.
- Pending and reconciliation queries are restricted to the current run generation and `Compensating` workflow state, tenant/platform scope and bounded reverse ordinal order.
- Plan validation now rejects duplicate source-step identities. Successful outcomes may enqueue the next reverse-ordinal item; proven-not-accepted retryable outcomes must enqueue a delayed continuation; permanent and indeterminate outcomes cannot auto-replay.

## Safety invariants

1. A compensation side effect is never invoked unless `mark_running` returns `true` after its transaction commits.
2. Compensation executes in the persisted reverse ordinal sequence. A later compensation cannot start while any lower ordinal is not `Succeeded`.
3. A worker finding a prior `Running` record must reconcile it; it must not call the handler again.
4. `Indeterminate` and permanent failures are operator/reconciliation cases, not automatic retry cases.
5. All mutations are scoped and fenced by the database-authoritative workflow lease.
6. A compensation `EffectId` remains stable across retries; request digest and event identity conflicts fail closed.

## Validation evidence

The source guard is `scripts/kf06_cont05_01_guard.py`; its JSON report is `conformance/evidence/kf06-cont05-01-source.json`. On 2026-11-21 it passed 27/27 checks. The repository Python regression suite passed 86/86 tests (`python -m pytest -q scripts/tests`). These checks validate source structure and Python harness behavior; they do not execute Rust or SQL. See `conformance/evidence/kf06-cont05-01-qualification.json` for the explicit gate record.

## Runtime gates not executed

- Rust compile, rustfmt, Clippy and Rust unit tests.
- PostgreSQL and MySQL live adapter integration, transaction rollback and deadlock tests.
- Multi-process race and stale-fence tests.
- Process kill after external compensation acceptance and subsequent reconciliation.
- Resource-side enforcement of compensation fences. This must be integrated into each protected resource adapter in CONT-05-02.

Status: `SOURCE_CONFORMANCE_ONLY`; runtime gates are `NOT_RUN` and KF06 is not production-accepted.
