# KF-03 CONT-03 — Lease-aware execution authority

**Status:** source implementation started; not production accepted  
**Baseline:** KF-03 CONT-02 repository  
**Security posture:** fail closed; durable-store and same-transaction qualification still required

## 1. Problem

A worker heartbeat that renews only the `jobs_queue` row is insufficient. The host execution context is independently authenticated and has its own expiry. If that attestation expires while the handler is still running, the worker must not retain execution authority merely because its database lease was renewed.

The opposite shortcut is also unsafe: removing the initial lease expiry from the signed context and relying only on the worker's memory of a successful claim would allow stale execution contexts to outlive the claim.

## 2. Implemented model

The implementation separates three facts:

1. **Immutable execution identity** — job ID, tenant, execution ID, payload, schema, attempt, retry budget, hard deadline, queue, status, owner, claim timestamp and monotonic claim generation.
2. **Mutable lease authority** — `lease_expires_at`, evaluated from the authoritative store clock and renewed only through `(job_id, generation, owner)`.
3. **Immutable execution context** — principal, tenant/plane, authorization/scope snapshot, profile deadline and pinned runtime generation.

`JobExecutionBindingV2` signs the immutable claim identity and deliberately excludes the mutable `lease_expires_at`. The lease itself is not trusted from the signed payload: it is re-read and renewed through the live store fence. The binding's version and kind are explicit so this serialization change cannot be mistaken for V1.

## 3. Refresh flow

1. `JobClaimBroker` authenticates the worker and obtains the durable claim directly from `JobClaimStore`.
2. It builds one host execution-context template with the claim's execution identity and pinned runtime snapshot.
3. `JobEngineRunner` verifies the broker-issued envelope with the Engine's pinned `ContextVerifier`.
4. `LeaseExecutionFence` reads the current durable job, verifies `running`, owner, generation and all immutable job fields, then calls fenced `renew_claim`.
5. The broker signs the same context template with the same immutable application-binding digest.
6. `Engine::refresh_verified_context` verifies that the current context already carries the expected claim digest, verifies the new signed envelope through the same pinned verifier/replay guard, and checks the new digest.
7. `VerifiedExecutionContext::refresh_from` accepts only the same verifier seal, issuer, key ID, audience, immutable snapshot digest and application-binding digest. It extends only the shared expiry; it cannot replace tenant, principal, scope, deadline or runtime snapshot.
8. `ExecutionPermit` retains both the verified context and the live fence. The in-memory, PostgreSQL and MySQL backends call the fence at backend entry and again immediately before making staged state visible/committing.

Concurrent refreshes use a mutex-protected shared expiry and monotonic maximum semantics. An older refresh cannot shorten a newer verified expiry. `Mutex` is used instead of `AtomicI64` so the context crate does not require 64-bit atomics on WASM targets; WASM cannot construct a `VerifiedHost` origin in any case.

## 4. Fail-closed behavior

- Invalid heartbeat policy or initial verification failure attempts a fenced defer of the exact claim.
- Unsafe returned expiry or re-attestation failure attempts fenced defer after the successful renewal.
- If compensation cannot prove the same generation and owner, the broker reports that lease recovery is required.
- Renewal failure cancels the handler future by dropping the execution path; no successful result is returned.
- The heartbeat task is joined on handler completion; heartbeat failure wins the select and invalidates the result.
- The context hard deadline remains bounded by the persisted job deadline and the System profile budget. A lease renewal never changes that deadline.
- Key ID is fixed during one running claim. Key rotation should retain the old key through the maximum in-flight execution window, or drain/requeue workers before revoking it.

## 5. Critical residual risks — do not waive

### 5.0 Job timeout versus System context deadline

`JobDef::default_timeout_secs()` is 300 seconds, but `JobEngineRunner::context_for_job_with_snapshot` currently caps the signed context deadline at the System profile's 60-second budget. `refresh_from` can extend the short attestation envelope only up to that immutable snapshot deadline. Therefore this model supports renewing authority only within a 60-second execution context; it does **not** currently prove that a job configured for 300 seconds can run for 300 seconds. Resolve this by introducing a dedicated bounded job execution profile or by splitting long jobs into short, independently fenced checkpoints. Do not remove the hard deadline or extend a context snapshot in place.

### 5.1 Revocation-to-commit atomicity

The current pre-commit fence is a separate `JobClaimStore` operation/connection. It narrows the race and rejects a generation that was already revoked/reclaimed when the check runs, but a privileged cancellation/defer can race **after the final check and before the business transaction commits**. This is not a proof of linearizable revocation relative to the business write.

Production acceptance requires one of:

- lock/read the job claim row in the same database transaction that commits business state, and hold the lock through commit; or
- an equivalent transactional fencing primitive with a documented lock order and failure model; or
- a strictly constrained revocation protocol that cannot revoke a live lease between the final check and commit, backed by database enforcement and operational controls.

A separate renewal connection must not be described as same-transaction fencing.

### 5.2 Connection-pool deadlock

The backend holds a transaction connection while `ExecutionFence::ensure_live` uses the job-store adapter. If both use the same saturated pool, every worker could hold one connection and wait for another, producing pool starvation/deadlock. Production must use a separate/reserved control-plane pool or prove a bounded connection budget, plus statement and lock timeouts.

### 5.3 External effects

The Engine fence protects Engine-owned transactional writes only. It cannot roll back an email, HTTP call, payment, file upload or other side effect made directly by a handler. Handlers must stage external delivery in a transactional outbox, and receivers must enforce idempotency and, where appropriate, a monotonic fencing token.

### 5.4 Replay/key lifecycle

The example host does not yet wire a production worker authenticator, KMS/secret-backed issuer, shared cluster replay guard, rotation/revocation lifecycle or tenant-scoped broker. The no-op observer also remains the default unless the host supplies an implementation.

## 6. Test evidence authored

Rust tests are added for:

- claim-binding stability when only `lease_expires_at` changes;
- immutable payload, attempt, owner, generation and execution identity changing the binding;
- re-attestation extending the expiry only for the same immutable context and application claim;
- rejecting a refreshed envelope for a different application claim;
- heartbeat re-attestation after the prior short signer TTL;
- reclaiming a claim while the old handler is blocked, then rejecting the old generation at the backend fence.

These tests have **not** been executed in this environment because Cargo/Rust tooling is unavailable. The source contract guard and Python tests are not substitutes for running the Rust tests.
