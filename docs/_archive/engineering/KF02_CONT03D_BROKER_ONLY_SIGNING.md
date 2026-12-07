# KF-02 CONT-03D — Broker-only execution attestation

## Objective

Remove `JobEngineRunner` as an alternate issuer of host execution contexts. A job runner must be an execution-only adapter: it may verify a broker-issued attestation and execute the exact bound durable claim, but it must not own a signing key or mint authority from a caller-supplied `DurableJob`.

## Changes

### Runner signing authority removed

- Removed `ContextIssuer` from `JobEngineRunner` state and imports.
- Removed `JobEngineRunner::new_with_context_issuer`.
- Removed the convenience paths `run_claimed` and `run_claimed_with_snapshot`, both of which previously built and signed contexts from caller-supplied job snapshots.
- Removed `run_claimed_with_context`, the raw-context compatibility adapter.
- Changed `run_claimed_attested` to `pub(crate)`: it is not a public API for callers to pair an arbitrary job with an arbitrary signed context.
- Kept context construction helpers available for policy inspection/testing. They do not sign and cannot be admitted by the verified engine execution path without a valid broker-issued attestation.

### Broker is the sole job-adapter signer

- `JobClaimBroker` retains the issuer privately.
- It authenticates the opaque credential, claims from `JobClaimStore`, validates claim owner, generation, status and lease margin, pins the runtime snapshot, and signs the exact `DurableJob` serialization.
- `BrokeredJobClaim::execute(self, ...)` consumes the claim and sends its contained job and signed context directly to the crate-private runner method.
- The public API exposes neither the issuer nor a parts-unpacking method that detaches the signed context from its durable job.

### Integration parity migration

- Replaced integration-test uses of runner-side signing with a test-only `WorkerAuthenticator` and `JobClaimBroker` fixture.
- Execution-success, authorization-denial, retry-state, duplicate-claim, tenant-plane, batch, chain, lease-fence and snapshot-context scenarios now use the broker as the ingress boundary.
- The test authenticator deliberately accepts a worker identifier for test purposes only. It is not suitable for production.

### Example worker posture

The example worker currently has no production credential verifier, signer-key provisioning path, or broker bootstrap connected to its selected database/replay store. Its old direct runner convenience call was removed. A worker name is only an ownership label, not proof of identity, so the host now refuses handler execution with a stable denied error until authenticated broker bootstrap is configured.

This is an intentional fail-closed state, not a claim that the example worker is fully operational. The worker's successful-dispatch tests still need to be migrated to inject a test broker/executor, and the production host still needs a real credential adapter and key/replay bootstrap.

## Security invariants

1. `JobEngineRunner` contains no `ContextIssuer` and no signing API.
2. Job-adapter signing occurs only in `JobClaimBroker::attest_claim`.
3. The engine verifies the signature and exact application binding before dispatch.
4. The runner's verified entry point is crate-private.
5. The claim and signed context remain encapsulated in a consuming `BrokeredJobClaim::execute` operation.
6. An unconfigured worker refuses execution; it does not downgrade to raw-context or unsigned execution.

## Known limitations

- `JobClaimBroker::new` still requires the host to supply a trusted `ContextIssuer`, `WorkerAuthenticator`, engine verifier configuration and a `JobClaimStore`. The example host has not wired these production dependencies.
- The current queue broker uses platform-wide `JobStore::claim`; a tenant-only broker port remains future work.
- A crash after claim but before attestation is handled by lease recovery. The broker's fenced compensation is best-effort and does not replace durable heartbeat/lease renewal.
- Rust compile, Cargo integration tests, Clippy, rustfmt, PostgreSQL/MySQL integration and distributed replay tests were not executable in this environment.
