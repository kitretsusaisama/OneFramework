# KF06 CONT-01 — Implementation Record

## Files changed

- `crates/platform-services/src/workflows/engine.rs`
- `crates/platform-services/tests/durable_workflow_saga_tests.rs`
- `scripts/kf06_workflow_guard.py`
- `scripts/tests/test_kf06_workflow_guard.py`
- `conformance/kf06/acceptance-contract.json`
- `conformance/evidence/kf06-cont01-source.json`
- `docs/engineering/KF06_DURABLE_WORKFLOW_RUNTIME.md`
- `docs/engineering/KF06_CONT01_BASELINE_AUDIT.md`
- `docs/engineering/KF06_CONT01_IMPLEMENTATION.md`
- `docs/runbooks/KF06_WORKFLOW_OPERATIONS.md`
- `BACKLOG.md`

## Implemented safeguards

1. A process-local execution token blocks concurrent runners for one instance.
2. The exact token is checked when the execution future drops.
3. Cancellation/panic while a side effect or compensation may be in flight quarantines the instance.
4. The workflow definition must validate and match the instance name.
5. Step names are unique and bounded; definition step count is bounded.
6. Checkpoints must be contiguous and agree with stable step names and current output.
7. Running, terminal, waiting and approval state admission is fail-closed.
8. A currently executing instance cannot be externally transitioned through the reference state API.
9. Regression tests cover concurrent-run rejection, cancellation quarantine, workflow-name mismatch, duplicate step names, approval gating and terminal replay rejection.

## Verification performed

- KF06 CONT-01 source conformance: **33/33 checks passed** (`conformance/evidence/kf06-cont01-source.json`).
- Repository Python guard/regression suite: **78 passed** (`python -m pytest -q scripts/tests`).
- Rust compilation and Tokio tests: **NOT RUN**; `cargo`, `rustc` and `rustfmt` are unavailable.
- Database integration: **NOT RUN**; live PostgreSQL/MySQL services are unavailable.

## Known limitations

- The reference engine is still process-local and is not a durable persistence implementation.
- It does not close the crash window between an external side effect and checkpoint commit.
- The step closure has no durable attempt context or stable external idempotency handle yet.
- Compensation state is still not persisted per action.
- Definition code cannot be fingerprinted from closure pointers; CONT-02 must introduce an immutable registered version/digest.
- Native Rust build/test execution was not possible in this environment.

## Acceptance

CONT-01 source acceptance is supported by the dedicated KF06 source guard and Python regression tests. Native compile, Tokio execution and process-kill runtime claims remain NOT RUN.
