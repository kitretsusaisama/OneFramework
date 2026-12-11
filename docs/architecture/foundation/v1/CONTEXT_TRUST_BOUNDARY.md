> **Historical baseline notice (KF-02):** This document records the pre-attestation vulnerabilities discovered during the original audit. Several items below have since been remediated in `v2/HOST-CONTEXT-ATTESTATION.md`: active context authority fields are behind an immutable private `Arc` view; the host SnapshotV2 attestation is implemented; raw `Engine::execute` fails closed; and all concrete execution backends require an engine-issued `ExecutionPermit`. Do not use the old “remaining security defects” list below as the current implementation status. The v2 document and current KF-02 acceptance report are authoritative.

# Execution-context trust boundary — pre-KF-02 audit baseline

## Implemented hardening

`platform/eghil-context::ExecutionContext` is an active process-local type:

- it does not implement `Serialize` or `Deserialize`;
- it contains a private construction seal, preventing downstream struct-literal construction;
- it carries private provenance distinguishing locally builder-issued values from values downgraded through the guest ABI;
- its data-only companion, `ExecutionContextSnapshotV1`, is versioned, rejects unknown fields and validates its schema version;
- the DTO has one explicit conversion: `into_guest_context`, which creates an active **guest-origin** context. This is a trust downgrade, not host authority promotion;
- the runtime generation is process-local and is not part of the snapshot.

The WASM host serializes only `snapshot_v1()`. The SDK deserializes `ExecutionContextSnapshotV1` and reconstructs a guest-origin context. The host engine, PostgreSQL backend, MySQL backend and in-memory execution backend call `ensure_not_guest_snapshot()` before execution. That closes the direct WASM snapshot-to-host-engine/database path at the source level.

Deserializing `ExecutionContextSnapshotV1` yields untrusted data. It does not authenticate the issuer, principal, tenant membership, scope, authorization revision or workload identity. The guest may inspect those values as contextual input, but they are not authority at host execution boundaries.

## Remaining security defects

The active context is not yet a verified authority object:

1. `ContextBuilder` remains public and accepts caller-supplied principal, actor, tenant, scope, ownership and authorization claims. It performs shape checks, not authentication or membership resolution.
2. Most fields remain public for compatibility. A caller holding a unique `Arc<ExecutionContext>` can use `Arc::get_mut` to mutate public authority-bearing fields before sharing the context. The private seal prevents struct literals, not mutation through public fields.
3. `BuilderIssued` is only a local-construction provenance marker. It is **not** cryptographic or otherwise independent proof that the builder's claims were authenticated.
4. No versioned host attestation binds the context to an issuer, audience, module/generation, tenant, principal, actor, capability set, expiry, nonce and context digest.
5. No verifier is enforced at every worker, queue, RPC, CLI and other possible dispatch boundary. The guest snapshot rejection covers the identified engine and execution-backend paths; it does not prove complete system-wide boundary coverage.

## Required security design before closure

1. Replace caller-accessible `ContextBuilder::build` with a host-only issuance path that consumes authenticated principal, tenant-membership and workload-resolution results.
2. Introduce a distinct `VerifiedExecutionContext` whose constructor is unavailable to ordinary application callers. Do not treat a public no-op verifier trait as proof of trust.
3. Move authority-bearing fields behind private storage and read-only accessors, or return an opaque frozen handle that does not expose a mutable `Arc`.
4. Bind an attestation to audience, module/generation, tenant, principal, actor, capability set, expiry, nonce and context digest.
5. Verify the attestation at every guest/worker dispatch boundary; reject unknown key IDs, stale generations, expired grants, audience mismatch, replay and tampering.
6. Version the host ABI and specify key rotation, replay protection, canonical encoding and verifier failure behavior.
7. Add forged snapshot, field mutation, cross-tenant substitution, replay, expiry, audience and generation mismatch tests, including runtime integration tests with actual Wasmtime.

No ad-hoc signature scheme was introduced in KF-02. Direct snapshot deserialization into the active host context is closed, and the identified guest-to-engine/database paths explicitly reject guest-origin contexts. KF-P02-G03 remains blocked until host issuance, immutability, attestation and complete verifier enforcement are implemented and tested.
