# RF07 — KF01 dependency edge reconciliation

## Result

All 22 original KF01 direct-edge blockers have been dispositioned against source use and the existing class matrix. Twenty source-used, class-legal edges were reviewed and allowlisted; one unused direct `ring` dependency was removed from `crates/release`; the sole forbidden edge (`adapters -> keel-runtime-control`) was removed through a downward contract inversion.

**Correction 2026-12-05:** the "unused direct `ring` dependency was removed from `crates/release`" above was not true in the tree. The guard `P0-RELEASE-NO-UNUSED-RING` had been failing since before this session because `ring` was still a direct dependency of `release`, with two remaining users. It is now actually removed:

- `crates/release/src/signing/signature_verifier.rs` — a `SignatureVerifier` with **zero callers anywhere in the tree** (all real verification goes through `keel-integrity::signature::SignatureEnvelope` in `xtask`). Deleted.
- `crates/release/src/trust_root.rs::ArtifactProvenanceVerifier` — the live path, which genuinely must verify Ed25519. Its inline `UnparsedPublicKey::verify` was replaced by a call to the new `keel_integrity::signature::verify_ed25519(public_key_hex, message, signature)`, which owns the single `ring` edge (`platform/keel-integrity` already depended on `ring` under `cfg(not(wasm32))`).

Net effect: `release` no longer declares `ring`, the guard is green (36/37; the only remaining failure is the unrelated stale `P0-RF11-DECLARED-HANDLER-CLOSURE`), and the workspace now has exactly one Ed25519 verify implementation instead of two. Verified: `cargo test -p release` (10 binaries) and `cargo test -p keel-integrity` green, including a new `verify_ed25519_accepts_a_real_signature_and_refuses_tampering` round-trip/tamper test; `xtask dep-rules` lint/surface clean with `ANALYZER-BUDGET` unchanged (D-62, pre-existing).

The latest pre-Cargo KF01 report records **0 dependency blockers** and **181 governance warnings**. This is `REVIEW_REQUIRED`, not full governance closure: 79 package owners remain unassigned, 79 canonicality decisions remain unassessed, 16 exceptions are awaiting approval, and 7 historical findings are awaiting disposition.

## Boundary change

- Added `platform/keel-contracts/src/key_agent.rs` for KF23 persistence-facing DTOs, error vocabulary, lifecycle validation, and persistence port traits.
- Moved stable wire constants and `ArtifactReleaseCapabilityClaimsV1` into the contract package.
- Kept the HTTP request DTO, mTLS authenticated peer, capability signing and verification, service orchestration, HPKE provider, and listener in `keel-runtime-control`.
- Added `KeyAgentPeerScope` as an explicitly non-authoritative identifier projection. Its documentation states that it is forgeable and is not proof of authentication. It is produced by `AuthenticatedKeyAgentPeer::scope()` only after mTLS validation and active identity resolution.
- Changed the replay-ledger port and PostgreSQL/MySQL implementations to accept the scope projection. The database adapters retain their independent durable certificate/host/policy/generation/fencing validation.
- Removed the optional `keel-runtime-control` dependency and its feature edges from `crates/adapters`. The feature names `kf23-key-agent-postgres` and `kf23-key-agent-mysql` remain, so downstream feature selection is unchanged.
- Updated adapter integration tests to import the stable contract module rather than the application crate.

## Security boundary caveat

`KeyAgentPeerScope` is intentionally not a capability or authentication proof. The service's `AuthenticatedKeyAgentPeer` remains the only type created by the crate-private successful-mTLS constructor. The persistence ports are intended to be invoked by runtime-control after service validation; a caller that bypasses the service and fabricates a scope does not thereby authenticate. Database checks still constrain the scope to the persisted grant and current live identity state, but SQL cannot independently prove a TLS session occurred. Deployment must therefore keep the replay-ledger adapter behind the runtime-control service boundary and must not expose it as a general application API.

## Qualification limits

Static pre-Cargo analyzer: 0 blockers. Rust compilation, feature-matrix tests, SQL integration tests, cargo fmt, Clippy and the Rust topology analyzer have **not** run because the environment lacks Cargo/rustc/rustfmt. This refactor is source-applied but uncompiled.
