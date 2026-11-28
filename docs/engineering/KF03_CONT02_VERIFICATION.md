# KF-03 CONT-02 Verification

## Source changes

- Added `HeartbeatPolicy` with bounded lease, interval, deterministic jitter and safety-margin validation.
- Added `BrokeredJobClaim::execute_with_heartbeat`.
- Changed `BrokeredJobClaim::execute` to use the default heartbeat policy.
- Renewals use `(job_id, claim_generation, owner)` and execute on Tokio blocking workers.
- Heartbeat failure cancels the in-flight execution future and returns no successful outcome.
- Handler completion signals and joins heartbeat shutdown; task errors are surfaced.
- Invalid policy triggers a fenced claim defer attempt before returning an error.
- Added an async Rust integration test for renewal during a delayed handler.
- Updated `BACKLOG.md` and the KF-03 source guard.

## Checks actually run

| Check | Result |
|---|---:|
| `python -m py_compile` for KF-03 guard and tests | PASS |
| `python -m unittest discover -s scripts/tests -p 'test_*.py' -q` | 68 passed |
| `scripts/kf03_lease_guard.py` | 17 PASS / 5 WARNING / 0 BLOCKER |
| `scripts/kf02_contract_guard.py` | 42 PASS / 6 WARNING / 1 BLOCKER |

## Not run

- Rust compilation, `cargo test`, Clippy and rustfmt: `cargo`, `rustc` and `rustfmt` are unavailable in this environment.
- The new Rust heartbeat integration test was authored but not executed.
- PostgreSQL and MySQL live adapter/migration/race tests were not run.
- No worker-host production authenticator/key/replay-store bootstrap was added in this increment.

## Remaining critical limitations

1. CONT-03 must solve the initial signed-context expiry versus renewed durable lease mismatch.
2. The synchronous store API relies on adapter-level statement and lock timeouts; an in-flight `spawn_blocking` call cannot be forcibly cancelled.
3. Dropping a handler future does not fence already-issued external side effects. Protected commits must check the current generation.
4. Deterministic async lifecycle tests for renewal loss, timeout, cancellation races and shutdown are still required.
5. KF-02 remains blocked by the missing `crates/build` workspace package and unrun native/database validation.
