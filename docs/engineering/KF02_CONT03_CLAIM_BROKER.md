# KF-02 CONT-03 — Authenticated Claim Broker Foundation

**Disposition:** Partial implementation. This is not production acceptance.

## Implemented in this slice

- Added `platform/eghil-jobs/src/claim_broker.rs` and exported it only on native targets.
- Added a configured `WorkerAuthenticator` port. The broker accepts bounded opaque credentials, resolves the worker identity through that configured authenticator, and rejects blank/control-character identities or identities without platform queue permission.
- The broker claims directly from `JobStore`; it does not accept a caller-supplied `DurableJob`.
- The broker checks the returned row is running, has a non-zero generation and claim timestamp, and is owned by the authenticated worker.
- The broker refuses claims inside a 30-second conservative lease-expiry margin and signs the exact versioned durable-job binding.
- Job execution contexts now expire at the earliest of the durable job deadline, system-profile deadline and claim timestamp plus the 900-second lease minus the 30-second skew margin.
- Added source-contract check `KF02-SRC-035` and kept the existing inherited build blocker visible.

## Deliberate constraints

`JobStore::claim` is a platform-wide queue operation. This broker therefore requires an authenticated principal with platform queue permission. Tenant-only worker claims must be implemented through a distinct tenant-scoped broker using `TenantJobStore`; do not pass tenant credentials into this platform broker.

## Not completed

1. `JobEngineRunner` still has legacy convenience signing methods. The new broker exists, but it is not yet the only signer path. Remove those methods and migrate the worker host and parity tests before claiming signer isolation.
2. A post-claim signing/context failure currently leaves the claim to expire naturally. Add a safe, fenced release/compensation path before enabling this in a production worker.
3. Durable lease heartbeat/extension is not implemented. The current 900-second lease remains fixed.
4. The broker authenticator has no concrete production implementation in this crate. Wire it to the worker's mTLS/service identity or equivalent credential-verification subsystem and prove tenant/queue policy resolution.
5. No live store reload is performed after claim because the current `JobStore` port returns the claimed row atomically. Adapter conformance must prove the returned snapshot is exactly the row whose generation was advanced.
6. Rust compilation and database integration qualification were not possible in this environment.

## Verification

- Python repository suite: 58/58 passed.
- KF-02 source audit: 39 PASS, 1 inherited BLOCKER, 6 WARNINGS (46 checks).
- Rust compiler, Cargo and rustfmt were unavailable; no Rust compile/test claim is made.

## Next required slice

CONT-03B must remove signer ownership from `JobEngineRunner`, make broker-produced claims the only route to `run_claimed_attested`, add a fenced claim-release path for issuance failures, and migrate the worker host. CONT-04 must add durable `lease_expires_at` persistence and heartbeat/renewal across in-memory, PostgreSQL and MySQL stores with a shared conformance suite.
