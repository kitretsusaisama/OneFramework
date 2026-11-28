# KF-02 CONT-03C — Fenced claim-release compensation

## Objective

A durable claim must not remain unnecessarily `running` when broker-side context construction or signing fails. The broker must attempt compensation using the exact store-issued claim fence, never an ID-only mutation.

## Implementation

- Added the composite `JobClaimStore` capability, requiring both `JobStore` and `JobStoreAdmin`.
- `JobClaimBroker` now requires `Arc<dyn JobClaimStore>`; a store that can claim but cannot perform fenced defer cannot be wired into the broker.
- Split post-claim work into `attest_claim` and compensation into `release_failed_attestation`.
- On attestation failure, the broker calls `defer_claim(job.id, job.claim_generation, authenticated_worker, now)`.
- The original attestation error is returned when compensation succeeds.
- If compensation fails, the broker returns a generic internal error and explicitly leaves lease recovery as the fallback. It does not leak adapter error details.
- Compensation refuses malformed/foreign claims and generation zero. It never uses legacy `defer`.

## Invariants

1. Only the authenticated worker identity is used as the owner fence.
2. Claim generation is mandatory and must be nonzero.
3. Compensation is a conditional state transition through the store's fenced `defer_claim` implementation.
4. A stale or expired fence cannot release a newer worker's claim.
5. Failure to compensate does not imply that the claim was released; lease recovery remains necessary.

## Limitations

- The current store API's `defer_claim` is synchronous and uses store-specific lease checks. Broker compensation has not been exercised against PostgreSQL or MySQL in this environment.
- This increment does not provide a durable heartbeat or lease renewal protocol.
- A process crash between `claim()` and compensation remains handled by lease expiry/reclaim, not by this in-process compensation path.
- The composite trait proves the capability is present at compile time; it does not prove that every external adapter implements the fencing semantics correctly.
