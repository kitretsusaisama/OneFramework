# KF-02 Durable Job Claim Fencing

**Status:** Implemented in source; database and Rust runtime qualification pending.

## Contract

`attempt` is a retry-budget counter. Admission defer refunds it and therefore it must never serve as a stale-worker fence.

`claim_generation` is an independent, monotonic claim epoch:

1. New jobs must enter the store with `claim_generation = 0`, no `claimed_by`, and no `claimed_at`.
2. Every successful pending claim or expired-running reclaim increments `claim_generation` atomically with the transition to `running`.
3. Admission defer may decrement `attempt`; it must not decrement or reset `claim_generation`.
4. Fenced completion, failure, defer and kill require the current generation, the current worker identity, `status = running`, a non-null claim timestamp within the 900-second claim lease, and a job deadline later than the store's current time.
5. Requeue and retry do not reset the generation. It is monotonic over the entire durable job lifetime.
6. A generation overflow must fail the claim; it must never wrap or reuse an earlier generation.

## Implemented source changes

- `DurableJob.claim_generation: u64` is serde-defaulted for compatibility with old serialized records.
- `DurableJob::validate_enqueue_state` rejects caller-seeded claim generations and claim ownership.
- In-memory, PostgreSQL and MySQL claim paths increment the generation independently of `attempt`.
- PostgreSQL and MySQL row mapping and INSERT statements persist the generation.
- PostgreSQL and MySQL fenced mutations compare generation, worker identity and live-lease timestamp.
- In-memory fenced mutations apply the same generation/owner/live-lease/deadline checks under one mutex.
- Claim/reclaim paths sweep expired hard deadlines to `dead`; expired running leases can be reclaimed only while the hard deadline remains live. Tenant-scoped sweeps do not affect other tenants.
- PostgreSQL and MySQL use database time for durable lease expiry; MySQL does not derive the lease cutoff from a worker host clock.
- Legacy ID-only `complete`, `fail`, `complete_for`, `fail_for` and `defer` compatibility methods fail closed. Tenant-scoped extension methods accept a claimed `DurableJob` and delegate to generation-fenced store methods.
- Unfenced administrative `kill` is restricted to unclaimed pending/failed jobs. Running jobs require `kill_claim` with the current generation and worker identity.
- The worker's `EGHIL_JOBS_ENGINE_PATH=0` direct-handler bypass has been removed. The verified engine path now fails closed when no trusted issuer is configured.
- Default implementations of the fenced trait methods fail closed so new stores cannot accidentally inherit unfenced behavior.
- PostgreSQL, MySQL and reversible migration-pair DDL add `claim_generation BIGINT NOT NULL DEFAULT 0` with a nonnegative constraint.
- The signed `DurableJob` application binding serializes the complete record, which now includes `claim_generation`.

## Adversarial regression

`parity_07_lease_expiry_reclaim_fences_stale_worker` covers:

- Worker A claims a job.
- Admission defer refunds the retry attempt.
- Worker B reclaims the job and receives a larger generation.
- Worker A's stale completion is rejected.
- The same worker A claims a separate job, defers it, and claims it again.
- The retry attempt is the same across the defer/reclaim cycle, but the generation is larger; the old same-worker token is rejected.

`enqueue_rejects_caller_seeded_claim_generation` verifies that a caller cannot choose its own initial epoch. Additional deadline/reclaim tests cover tenant-isolated expiry sweeps, new-generation reclaim with old-worker rejection, and mutation rejection after the hard deadline. An in-memory compatibility regression proves ID-only completion/failure/defer and running-job kill cannot mutate an active claim.

## Explicitly unresolved

This is not yet a fully trusted production job-claim boundary:

- `JobEngineRunner` still has a convenience signing path that can sign a supplied job object. It must be removed or isolated behind an authenticated claim broker that reloads a live claim from the store and owns the signing capability. The worker path now fails closed without a trusted issuer; it is not yet wired to a production broker.
- The 900-second lease is currently a fixed store contract; no durable heartbeat/lease-extension API is implemented in this slice.
- Database migrations and adapter SQL have not been exercised against live PostgreSQL or MySQL instances.
- Rust compilation, tests, Clippy and formatting have not run because the workspace is missing `crates/build` and the environment lacks the Rust toolchain.

## Required qualification matrix

| Scenario | Expected result |
|---|---|
| Fresh claim | Generation increments exactly once |
| Reclaim after lease expiry | Generation increments; prior worker is fenced |
| Defer then same worker reclaims | Retry attempt may repeat; generation must increase |
| Old generation with current worker name | Reject |
| Hard job deadline elapsed before claim | Mark dead; do not claim or reclaim |
| Hard job deadline elapsed while running | Terminalize during claim sweep; reject terminal mutation |
| Tenant-scoped deadline sweep | Affect only selected tenant |
| ID-only terminal mutation or defer | Deny without changing a running claim |
| ID-only administrative kill of running job | Reject; require `kill_claim` |
| Current generation with wrong worker | Reject |
| Current generation after lease expiry | Reject |
| Generation overflow | Claim transaction fails atomically |
| Caller enqueues nonzero generation | Reject before persistence |
| Tenant A token used against tenant B job | No mutation; no existence oracle |
| Concurrent claimers | Exactly one claim transition wins; generation increments once |

