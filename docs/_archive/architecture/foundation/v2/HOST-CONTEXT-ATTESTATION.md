# KF-02C — Host Execution Context Attestation

**Protocol status:** Implemented source slice; integration and production acceptance remain blocked.

## 1. Trust domains and wire formats

KEEL now has two intentionally different context wire contracts:

- `ExecutionContextSnapshotV1` is the reduced data-only DTO used by the WASM guest downgrade. It is not an authenticated host context, cannot recreate the active host object, and continues to become `GuestSnapshot` when reconstructed by the SDK. Its omission of the runtime pin is deliberate for this guest ABI.
- `HostExecutionContextSnapshotV2` is the native host-to-host attestation payload. It contains the `ExecutionContextSnapshotV1` authority/request fields **plus the exact `RuntimeSnapshot`** pinned by the issuer. The envelope and claims are version 2. This prevents a valid signature from being attached to a context whose runtime generation is silently replaced with the boot generation.

`SignedExecutionContextV2` contains:

- `schema_version = 2`;
- `snapshot.schema_version = 2`;
- the reduced context payload (whose nested schema remains V1);
- the exact pinned runtime snapshot, including generation, route/config/feature/policy revisions and module pins;
- `ContextAttestationClaimsV2` with issuer ID, key ID, audience, issue/expiry times, a random 128-bit nonce, and SHA-256 of the complete serialized host V2 snapshot. An optional application-binding SHA-256 is signed as part of the same claims (maximum 1 MiB input; ordinary request attestations omit it);
- `ContextAttestationV2.signature_hex`, a detached Ed25519 signature over the serialized claims.

The snapshot digest covers both context and runtime values. Changes to tenant, principal, actor, scope, ownership, authorization revision, feature revision, plane, credential abilities, profile, locale, timezone, deadline, runtime generation, route/config revisions or module pins invalidate the signature.

The host V2 payload validates the runtime snapshot schema and active generation. It also bounds module-pin cardinality to 4,096 and limits module names, digests and revision tokens. The caller-facing transport must still enforce a request-body size limit **before Serde deserialization**; post-deserialization shape checks do not prevent an oversized HTTP body from consuming memory.

## 2. Signing and trust configuration

`ContextIssuer` loads an Ed25519 PKCS#8 private key and signs a local context after checking that it is not guest-origin. A signer is authority-bearing: possession of its private key is permission to assert every field it signs.

The signer API does not itself perform authentication, membership resolution, tenant lookup, scope evaluation or policy pinning. The host application must isolate the signer behind those trusted steps and must not expose it to operation handlers, plugins, untrusted extensions or callers. A signature proves that the configured key-holder signed the payload; it does not prove that the key-holder's input was correct.

`ContextTrustRoot` is a strict versioned TOML configuration. Each key binds an issuer ID and key ID to one Ed25519 public key, explicit audiences, a maximum lifetime (hard cap five minutes) and a revocation flag. Unknown fields, duplicate key IDs, malformed public keys and invalid limits are rejected. The trust root is loaded at trusted startup and the engine pins a `ContextVerifier`; request data cannot select its key or audience.

See `trust/context-signing.example.toml` for configuration shape only. Its all-zero public key is a placeholder and will not verify signatures. Private keys must be provisioned and stored outside the repository using operator-controlled secret management or an HSM/KMS integration.

## 3. Verification and replay

`ContextVerifier` checks, in order:

1. envelope, claims and host snapshot versions;
2. context and runtime snapshot schemas and structural bounds;
3. issuer/key mapping, revocation state and exact audience allowlist;
4. positive lifetime, trust-root TTL cap, bounded clock skew and expiry;
5. execution deadline not exceeded;
6. SHA-256 digest of the entire V2 context-plus-runtime snapshot;
7. optional application-binding SHA-256 covered by the same Ed25519 signature;
8. Ed25519 signature over claims;
9. one-time nonce reservation using `ContextReplayGuard`;
10. conversion to a privately constructed `VerifiedHost` context.

The replay interface must implement atomic insert-if-absent across all replicas accepting the same issuer. Its key is `(issuer_id, nonce)` and the record remains until expiry. The bounded `InMemoryContextReplayGuard` is only for tests or one-process development. A PostgreSQL adapter now performs atomic reservation using a uniqueness constraint and forced platform-only RLS; production bootstrap still must wire every verifier replica to the primary database through the dedicated `kelson_platform` pool and pass cross-replica race tests. MySQL has no equivalent adapter yet. Storage errors and capacity exhaustion fail closed.

## 4. Authority immutability

`ExecutionContext` stores authority-bearing data in a private `Arc<ExecutionContextView>`. Downstream code can read fields through immutable `Deref`, but the type implements no `DerefMut`; obtaining `&mut ExecutionContext` from a uniquely owned outer `Arc` no longer permits changing the underlying fields.

The public `ContextBuilder` remains a local construction API and is explicitly **not** proof of authenticated identity. It creates `BuilderIssued` contexts. Only the verifier's private conversion path creates `VerifiedHost`. Guest snapshot conversion creates `GuestSnapshot` and cannot be promoted through the signer.

## 5. Engine and backend enforcement state

- `Engine::with_context_verifier` pins the verifier during startup.
- `Engine::execute_attested` verifies `SignedExecutionContextV2` and invokes the private verified execution path.
- The verified wrapper stays alive over the async execution and exposes only immutable context data.
- The deprecated raw `Engine::execute(Arc<ExecutionContext>, ...)` remains callable for source compatibility but unconditionally returns `DENIED`; it never enters the execution pipeline.
- `ExecutionBackend::run` now requires a non-cloneable `ExecutionPermit` whose constructor is crate-private to `keel-engine`. The engine creates it only after checking its Engine-bound `VerifiedExecutionContext`. PostgreSQL, MySQL and in-memory backends validate the permit against the context and plan before connection acquisition, transaction begin or in-memory unit construction. The permit retains the exact immutable context allocation and checks execution, principal, tenant, plane, correlation, operation and profile; a copied context object with identical scalar values is not an accepted substitute.
- `CommandBus` exposes `verify_context`, `dispatch_verified` and `dispatch_handler_verified` for one-verification/multi-operation ingress. Its raw-context dispatch adapters remain deprecated and fail closed.
- Agent and job execution paths use signed verification and engine-bound contexts. Job attestation binds the complete versioned serialization of `DurableJob`—payload, schema version, attempt, queue, status, deadline, tenant, worker identity, claim timestamp and execution ID—and the adapter recomputes the digest before dispatch. Job ID/principal, tenant and plane are also compared to the verified context. The job execution context deadline is set to the minimum of the persisted job deadline and the resolved System-profile timeout.

## 6. Explicit limitations

1. External HTTP/CLI ingress still needs full end-to-end authentication, membership and scope resolution before it receives signer access; the internal agent/job/command adapters are not proof that every external dispatch boundary is migrated.
2. A PostgreSQL cluster-wide replay adapter and platform-only RLS migration exist, but production bootstrap has not demonstrated that every verifier replica uses the primary database through the dedicated `kelson_platform` pool. MySQL has no equivalent shared replay adapter.
3. Key storage, rotation rollout, HSM/KMS integration and emergency revocation propagation are not implemented.
4. Job attestation binds the complete current `DurableJob` record, but `DurableJob` does not contain an independently verifiable monotonically increasing lease-fencing generation/token. The context deadline is capped by the earlier of the durable job deadline and System-profile timeout, but this does not replace a store-issued lease fence. `JobEngineRunner` also retains a convenience local-signing path; production must isolate signer access behind an authenticated claim broker and bind the store-issued fence before execution. Until then, stale-lease prevention is not fully attested.
5. Signer isolation from plugins and handlers is an application deployment responsibility and has no compile-time capability barrier yet.
6. The WASM guest V1 snapshot intentionally does not carry runtime state; if a guest feature requires generation-pinned runtime semantics, that should be a separate reviewed guest DTO contract rather than silently promoting V1.
7. Rust compile/test/Clippy and native/WASM target checks remain unrun because the workspace is missing `crates/build` and the execution environment has no Rust toolchain.

## 7. Adversarial Rust tests added (not executed here)

The source contains tests for trust-root strict parsing and duplicate keys, builder-vs-verified provenance, guest signer rejection, successful signature verification, context and runtime snapshot tampering, exact runtime-generation preservation, oversized runtime module-pin sets, audience mismatch, invalid signature, tenant substitution, future issue time, expiry, revocation, replay and bounded replay-store behavior.

Before production acceptance, run those tests with the Rust toolchain; add shared-store race tests across independent verifier instances; test authenticated ingress plus all direct persistence paths; and test request-body caps before deserialization.


## Cluster-wide replay reservation

The production `ContextVerifier::new` constructor accepts only a replay store
that declares `ClusterWideAtomic` consistency. The in-memory guard reports
`ProcessLocal` and is accepted only through the explicitly named
`new_local_for_development` constructor.

`adapters::database::postgres::PgContextReplayGuard` implements an asynchronous
atomic reservation using one `INSERT .. ON CONFLICT .. DO UPDATE .. WHERE ..
RETURNING` statement. The migration `20261119000001_context_attestation_replay.sql`
creates the global nonce table with a primary key on `(issuer_id, nonce)`, an
expiry index, forced RLS and a platform-only policy. Its pool must authenticate
as `kelson_platform` and target the primary database. It must not use a tenant
pool or an asynchronously replicated read replica. Expired rows are removed by
the bounded `prune_expired` maintenance method; cleanup failure does not make
verification accept a duplicate nonce.

The store interface is async so adapters do not block runtime executor threads.
The verifier validates the signature and claims before reserving the nonce, and
fails closed when the shared store is unavailable. The PostgreSQL implementation
is present but not proven as part of production bootstrap. MySQL must not be used
as the production replay authority until an equivalent adapter is implemented
and conformance-tested.
