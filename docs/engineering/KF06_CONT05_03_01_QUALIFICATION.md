# KF06 CONT-05-03-01 Qualification Record

**Status:** `SOURCE_CONFORMANCE_ONLY` — not runtime or production accepted.  
**Runtime qualification:** `NOT_RUN`.

## Implemented source candidate

- Authenticated actor capability for principal/scope; raw request identity is not part of `ApprovalDecisionRequest`.
- Injected policy authorizer and persisted policy-version equality check.
- Database-clock approval-gate snapshots, approved-vote count and idempotency record lookup.
- Bounded optimistic approval service with exact-decision replay, including re-authorization and gate policy/expiry integrity checks before returning workflow data.
- Expired/resolved gate race classification after the final locked adapter decision rejects a stale optimistic snapshot.
- Snapshot corruption check rejecting an approved-vote count above the immutable quorum.
- Database-authoritative quorum, expiry, distinct-principal and final state checks remain inside the transaction adapters.
- Atomic approval decision + workflow state + append-only event + KF04 wake-up.
- PostgreSQL/MySQL bounded approval expiry sweeps using database time and instance-before-gate lock order.
- Reversible PostgreSQL/MySQL index migration for unresolved approval expiry scans.
- Rust contract tests for quorum target state, dual-control bounds and database-clock expiry comparison.

## Evidence

Source-conformance and Python regression results are emitted in:

- `conformance/evidence/kf06-cont05-03-01-source.json`
- `conformance/evidence/kf06-cont05-03-01-qualification.json`

Executed evidence in this environment:

| Check | Result | Meaning |
|---|---:|---|
| CONT-05-03-01 source guard | **30/30 passed** | Required source markers/contracts are present; not a Rust compile test |
| Repository Python suite (`python3 -m pytest -q scripts/tests`) | **88 passed, 0 failed** | Existing Python regression suite passes |
| Rust `cargo test` / `fmt` / `clippy` | **NOT_RUN** | Cargo/rustc/rustfmt are unavailable |
| PostgreSQL live integration | **NOT_RUN** | No client/server endpoint available |
| MySQL live integration | **NOT_RUN** | No client/server endpoint available |
| Host authentication/policy wiring | **NOT_INTEGRATED** | Adapter ports exist; real host implementation remains open |

## Not run / blocked

- Rust toolchain is unavailable: Cargo, rustc and rustfmt are not present.
- PostgreSQL and MySQL live endpoints are unavailable; SQL locking, migration execution, RLS and concurrent decision/expiry races remain unverified.
- Concrete host `AuthenticatedWorkflowActor` and production `WorkflowApprovalAuthorizer` implementations are not wired into `eghil-host-worker` in this sub-increment.
- Cross-tenant adversarial API tests and policy rollover tests are authored as required qualification gates, not reported as executed.
- Durable timer worker, event-wait ledger, suspension/resume timer preservation and workflow deadline sweeps remain in CONT-05-03-02.

## Release decision

CONT-05-03-01 is a source candidate only. No claim of native Rust compilation, live database correctness or production acceptance is made. KF06 remains `IN_PROGRESS_SOURCE_CANDIDATE_NOT_ACCEPTED`.
