# KF-03 CONT-02 — Brokered worker heartbeat orchestration

## Scope

CONT-02 adds a structured heartbeat lifecycle to the broker-issued claim execution path. `BrokeredJobClaim::execute` now delegates to `execute_with_heartbeat` using the default policy; callers that need an explicitly tuned policy may call `execute_with_heartbeat` directly.

## Policy

`HeartbeatPolicy` contains:

- `lease_secs`: requested renewal lease, bounded by `MAX_CLAIM_LEASE_SECS`;
- `interval_secs`: base renewal cadence;
- `max_jitter_secs`: bounded deterministic positive jitter derived from job ID, claim generation and tick;
- `safety_margin_secs`: minimum remaining lease margin required after a renewal result.

The current source default uses a 900-second lease, a 15-second base interval, up to 5 seconds of deterministic jitter and a 10-second safety margin. These values were tightened in CONT-03 to support refresh within the current short attestation lifetime; they are source defaults, not tuned production SLOs. Policy validation rejects zero values, lease values above the store maximum and schedules that cannot fit within the lease safety budget.

## Lifecycle

1. Validate the policy before starting handler execution. If invalid, attempt fenced defer using the claim's exact ID, generation and owner.
2. Start the heartbeat task before polling the engine execution future.
3. At each interval, call `renew_claim(job_id, generation, owner, lease_secs)` on a Tokio blocking worker because the current storage port is synchronous.
4. Reject a returned expiry that is inside the safety margin or beyond the job hard deadline.
5. Race handler execution against heartbeat completion. A heartbeat error or unexpected stop wins, drops the execution future and returns no successful outcome.
6. When handler execution finishes, signal heartbeat shutdown and join the task. Do not discard heartbeat errors.
7. The caller must still perform terminal mutation with the original fenced `(job_id, generation, owner)` tuple.

## Security and correctness boundaries

- Renewal uses the full durable claim fence; owner-only keepalive is not accepted.
- A failed or stale renewal does not return a success outcome.
- Dropping the handler future is best-effort cancellation, not a fence for external side effects. Every durable side effect must independently validate the current claim generation at commit time.
- A synchronous database call already running in `spawn_blocking` cannot be force-cancelled. Database statement/lock timeouts must be configured by each adapter/connection pool. The heartbeat task is joined after in-flight renewal returns.
- The default `execute` path now always uses heartbeat orchestration; the non-heartbeating broker execution path is not exposed as the normal public operation.

## Superseded by CONT-03 — lease-aware execution authority

At the time CONT-02 was authored, renewal did not refresh the signed context. CONT-03 now adds broker-controlled re-attestation for the same immutable application claim, plus a live fenced guard at backend entry and pre-commit. The context deadline remains immutable. This is source implementation only: native Rust tests and database race qualification have not run, and the 60-second System profile versus 300-second default job timeout remains unresolved. See `KF03_CONT03_LEASE_AUTHORITY.md`.

## Verification status

- Python source/contract tests: 68 passed.
- KF-03 structural guard: 17 PASS, 5 WARNING, 0 BLOCKER.
- Rust integration test authored for renewal during a delayed handler, but not executed because Cargo/rustc are unavailable.
- No live PostgreSQL/MySQL integration or concurrency tests were run.

This is source implementation progress, not KF-03 acceptance or production qualification.
