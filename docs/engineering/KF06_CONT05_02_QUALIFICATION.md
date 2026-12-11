# KF06 CONT-05-02 Qualification Record

**Status:** `SOURCE_CONFORMANCE_ONLY` — not production accepted.

## Source implementation

- Version-pinned compensation handler registry using exact immutable definition reference, source step, compensation step and manifest handler key.
- Bounded one-item-per-invocation compensation runner with semaphore backpressure and drain operations.
- Durable workflow lease acquisition, heartbeat renewal with a per-renewal timeout, loss cancellation and exact lease/fence outcome commit.
- Intent is committed as Running before the handler runs.
- Provider idempotency key is the stable persisted EffectId; normalized request digest is passed to the handler.
- Timeout, panic and task cancellation are classified as Indeterminate. Lease loss leaves the ledger Running for reconciliation.
- Retry only follows outcomes explicitly proving non-acceptance and the immutable source-step retry policy.
- PostgreSQL/MySQL same-transaction workflow lease validation helpers are provided for resource adapters.
- Documentation requires an additional KF05 resource-specific token for resources shared across workflow instances; it must be validated in the same transaction as the business mutation.

## Executed checks

- CONT-05-02 source-conformance guard: **31/31 passed**, recorded in `conformance/evidence/kf06-cont05-02-source.json`.
- Repository Python regression suite: **87/87 passed** (`python3 -m pytest -q scripts/tests`).
- KF06 source regression guards: CONT-01 33/33, CONT-02 54/54, CONT-03 55/55, CONT-04-01 43/43, CONT-04-02 27/27, CONT-04-03 39/39, CONT-05-01 27/27 and CONT-05-02 31/31.
- KF04 outbox source guard: **66/66 passed**.
- ZIP integrity: `unzip -t` passed for the final archive (recorded in qualification JSON).

## Not run / blocked

- Rust build, rustfmt, Clippy and Tokio tests: `NOT_RUN_TOOLCHAIN_UNAVAILABLE`.
- PostgreSQL and MySQL live adapter tests: `NOT_RUN_ENDPOINT_UNAVAILABLE`.
- Multi-process lease-turnover and process-kill tests: `NOT_RUN`.
- Provider idempotency and post-acceptance lost-response tests: `NOT_RUN`.
- Per-application resource fence instrumentation: `APPLICATION_ADAPTER_INTEGRATION_REQUIRED`.
- `eghil-host-worker` runner composition: `NOT_INTEGRATED`.
- End-to-end saga final-state transition after every compensation succeeds: remains a separate lifecycle/finalization requirement.

## Cross-phase blockers

- Workspace references missing `crates/build/Cargo.toml`.
- KF-01 dependency-policy review and KF-02/KF-03 native/runtime qualification remain unresolved.

Python source checks validate source structure only; they do not prove the Rust crate compiles or the SQL adapters behave correctly under a real database.
