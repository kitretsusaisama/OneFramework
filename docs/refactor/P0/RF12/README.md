# RF12 — Serving Generation and Executable Bundle Integration

**Status:** strong serving-plane source exists; cryptographic executable-artifact closure is not complete.

## Implemented source behavior

`crates/runtime/src/serving/mod.rs` holds immutable generations and generation-indexed handler tables. `publish_with_handlers()` validates that every route's handler ID exists before the generation pointer is promoted. Request admission pins the generation and its handler table under the same publication lock. A request resolves route, authorization policy and handler through that same pin. In-flight requests may finish on the old generation while new requests pin the new one. Request context includes tenant/principal/capabilities, generation, monotonic deadline, cancellation token and resource budget.

## Remaining trust gap

`platform/keel-runtime-control/src/serving_bridge.rs` explicitly says the serving generation UUID/content digest is derived from the control snapshot digest, but the executable handler bytes are not attested by that digest. The bridge is in-process serialization across separate control journal/snapshot and serving stores, not a crash-atomic transaction. A process crash between commits requires exact artifact-backed recovery.

## Required integration

- Signed artifact manifest includes each executable module/handler digest, ABI, module/version identity, dependency closure and build provenance.
- Verify signature, signer role, revocation, ABI and digest before executable code can enter the handler table.
- Bind the exact verified artifact manifest digest into the generation ID and activation record.
- Persist or reconstruct the complete executable closure for recovery; reject missing artifacts before traffic admission.
- Test old/new generation races, rollback, failed activation and pruning after last lease release.

## Acceptance

A generation is admissible only when its control snapshot, executable artifact closure, handler table, policy/config and schema compatibility share one immutable verified identity. In-flight requests never cross generations. Missing, altered, revoked or ABI-incompatible executable bytes prevent publication and keep admission closed.
