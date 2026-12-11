# Clock, deadline and budget semantics — KF-02

- Wall-clock timestamps (`OffsetDateTime`) describe civil/UTC time and are suitable for audit records and persisted schedules.
- `MonotonicInstant` and kernel `Deadline` describe elapsed-time budgets and must not be serialized across processes or compared to wall-clock values.
- `testkit::DeterministicClock` implements the kernel `Clock` trait with deterministic wall and monotonic domains. `advance` moves both; `set_utc` simulates wall-clock correction without changing the monotonic domain. It remains in testkit rather than production kernel to avoid shipping a second production clock implementation.
- `Deadline::try_from_timeout` must be used for untrusted/configured durations because `Instant::checked_add` can fail for out-of-range values.
- Resource budgets use explicit per-resource caps. An absent cap currently means unbounded; callers requiring a hard limit must set it explicitly. A future hardening phase should consider a deny-by-default budget profile for untrusted execution.
- Legacy `eghil-core::Deadline` currently has wall-clock and serialization semantics. It must be renamed/replaced through a compatibility migration, not type-aliased to the monotonic kernel deadline.
