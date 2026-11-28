# KF06 CONT-05-04-02-01 — Qualification record

**Source status:** implementation candidate assembled
**Release status:** `NOT_ACCEPTED_BLOCKED`

## Source-level evidence

- Typed execution projection and state/outcome validation.
- Host-authenticated worker capability and injected pinned-policy authorizer.
- Policy reauthorization on claim, heartbeat and finish.
- PostgreSQL and MySQL implementations of claim, renewal, finish and bounded expired-claim reconciliation.
- Stable host-supplied claim request IDs and a per-attempt persistence table, separate from the latest-action projection, to preserve idempotent retries across later attempts.
- Each retry receives its own creation timestamp; projection timestamps move with the latest attempt while attempt-history creation remains immutable.
- Full worker/scope/instance/action/policy identity checks on renewal and finish; terminal timestamps/evidence are canonical and claimed records cannot carry terminal metadata.
- Expiry reconciliation rejects missing parent rows and payload-to-key scope/identity mismatches rather than repairing corrupted rows.
- Terminal outcomes require an opaque evidence reference; worker outcomes use governed evidence-store references, while expiry reconciliation points to its exact hash-chained audit event via `evidence://kelson/recovery-audit/{event_id}`.
- Existing KF05 authority reused for claim epoch allocation, resource-side projection checks, renewal and exact release.
- Reversible PostgreSQL/MySQL migration v12, migration manifest registration and root mirrors.
- Source conformance guard and engineering/runbook documentation.

## Final source verification — 2026-11-22

- `python scripts/kf06_cont05_04_02_01_guard.py`: **49/49** source-conformance checks passed.
- `python -m pytest -q scripts/tests`: **96 passed, 0 failed**.
- Migration manifest parsed and registered exactly one reversible v12 PostgreSQL/MySQL pair.
- Root PostgreSQL and MySQL migration mirrors are byte-identical to the registered up-migration files.

These are source-level checks only. Python guard tests validate repository structure and source markers; they cannot prove Rust type correctness, transaction semantics, DB locking, RLS, failover, or performance.

## Not qualified

`cargo`, `rustc`, and `rustfmt` were unavailable; live PostgreSQL/MySQL client endpoints were also unavailable in this environment. No native build or SQL execution is claimed.

## Acceptance gates

1. `cargo fmt --all -- --check`, `cargo check --workspace --all-targets --all-features`, full test/doc-test matrix and Clippy with warnings denied on pinned Rust 1.92.
2. Clean-install, v11-to-v12 upgrade and rollback on supported PostgreSQL/MySQL versions.
3. Concurrent claims: one winner; same request ID is idempotent for the same authenticated worker and policy; request-ID reuse across another action/worker conflicts; exact heartbeat succeeds only for live current token; stale/expired token cannot finish or renew.
4. Outcome matrix: success, proven-not-accepted retry, permanent failure, indeterminate, and process expiry.
5. Retry cap: no more than five attempts; only proven-not-accepted produces a retryable projection.
6. Expiry sweep under concurrent heartbeat, finish, policy expiry and workflow terminal transitions; expired claims resolve to indeterminate and never re-claim.
7. PostgreSQL tenant RLS and platform role tests; MySQL least-privilege or equivalent tenant isolation proof.
8. Multi-process crash/failover and measured p50/p95/p99/SLO evidence.
9. Production host identity, authorization provider, worker loop, expiry loop, metrics, alerts and shutdown integration.

Until all gates have retained evidence and release-owner approval, this increment is not production accepted.
