# RF12 — Serving Generation and Executable Bundle Integration

**Status:** the signed executable-artifact manifest is **implemented** and the
handler-byte → generation binding is in place (RF12-001, green). The remaining
open work is host-side wiring of a `RuntimeGenerationArtifactPort` implementation
(see "Still open").

## Executed 2026-12-04 — the signed executable manifest and the byte binding

The gap this closes: `publish_locked` checked handler-ID *presence* against
`behaviour.router.handler_ids()`, but attested nothing about handler *bytes*. A
materializer could return different code under the same generation and every
existing check would pass. `ArtifactEncryptionManifestV1` (`keel-integrity`) is
the encrypted-artifact axis and `ModuleAttestation` the filesystem-module axis;
neither covers executable-bundle contents.

`platform/keel-runtime-control/src/executable_manifest.rs`, gated
`#[cfg(all(feature = "fleet-trust-enforcement", feature = "serving-bridge"))]`:

- `ExecutableArtifactManifest` — versioned (`kelson.executable-manifest.v1`),
  `deny_unknown_fields`, detached signed statement carrying the generation
  (`RuntimeGenerationRef`), ABI tag, module identity/version/digest, the dependency
  closure, build provenance (builder, source commit, reproducible), the executable
  bundle digest, and the complete `handler_id -> sha256` set. Every field that can
  change what code runs is inside the signature.
- `verify_signed(...)` — cryptography first (Ed25519 envelope against the pinned
  `TrustRoot`: `alg`, revocation, trust, signature), then the **signing role**
  (`executable-artifact`, deliberately distinct from `host-identity`: proving what
  a host is must not authorise shipping code), then strict parse + shape
  validation, then binding to the exact generation, ABI and bundle digest. A
  valid signature over the *wrong* artifact is refused.
- `VerifiedExecutableManifest::admit_handlers(produced)` — the byte-level gate and
  the one that matters at publication: every signed handler must be present with
  the exact signed digest, **no unsigned handler may appear**, and no signed
  handler may be missing. Errors are `ERR_EXECUTABLE_HANDLER_ALTERED` /
  `_UNSIGNED` / `_MISSING`.

The binding: `distributed_serving.rs` now folds the manifest digest into the
`kelson-serving-materialization/v1` preimage (`materialization_binding`), and
`VerifiedRuntimeArtifact` carries an optional `verified_manifest` while
`MaterializedRuntimeGeneration` carries the materializer's real
`handler_digests`. `admit_handlers` runs before the generation ID is built and
before `publish_with_handlers`, so a mismatch quarantines the node with
`executable_manifest_handler_mismatch` and keeps admission closed — the code never
reaches the handler table.

Executed: `cargo test -p keel-runtime-control --features "serving-bridge,fleet-trust-enforcement" --lib`
→ **56 passed; 0 failed** (7 new manifest tests + the binding test).

| Test | Property |
|---|---|
| `a_signed_manifest_verifies_and_names_its_signer` | happy path; digest is 64 hex |
| **`altered_handler_bytes_are_refused_before_publication`** | **RF12-001**; with an intact-set control so the pass isn't vacuous |
| `an_unsigned_handler_is_refused_even_when_the_signed_ones_match` | exact closure: extra and missing both refused |
| `a_manifest_tampered_after_signing_does_not_verify` | signature covers the statement; original still verifies |
| `a_key_without_the_signing_role_is_refused` | trusted ≠ authorised; role is not implicit |
| `the_manifest_is_bound_to_generation_abi_and_bundle` | signature over the wrong artifact is not enough |
| `the_canonical_digest_ignores_array_order` | reordering cannot fork one signed manifest into two identities |
| `the_signed_manifest_digest_changes_the_generation_binding` | digest moves the generation ID; no-manifest form is byte-identical to pre-RF12 |

All four feature combinations compile (`default`, `serving-bridge`,
`fleet-trust-enforcement`, `--all-features`), and no warning is attributed to the
new code.

**Still open (not claimed):** `verify_signed` is a library function with no
committed `RuntimeGenerationArtifactPort` that calls it — there was none before RF12
either, so this is host wiring, not a regression. Persistence/reconstruction of the
closure on recovery, and the RF12-002/003 concurrency/pruning lanes, are unchanged.

## Implemented source behavior

`crates/runtime/src/serving/mod.rs` holds immutable generations and generation-indexed handler tables. `publish_with_handlers()` validates that every route's handler ID exists before the generation pointer is promoted. Request admission pins the generation and its handler table under the same publication lock. A request resolves route, authorization policy and handler through that same pin. In-flight requests may finish on the old generation while new requests pin the new one. Request context includes tenant/principal/capabilities, generation, monotonic deadline, cancellation token and resource budget.

## Remaining trust gap

`verify_signed` and `admit_handlers` are the verifier and the publication gate;
what remains is a host-side `RuntimeGenerationArtifactPort` that actually calls
them (fetch → verify signature → hash real bytes → return the verified artifact).
Until one exists, a deployment that enables `fleet-trust-enforcement` must supply
it; the library cannot attest bytes it never sees. The remote control journal and
the serving store remain separate commits, so a crash between them still requires
exact artifact-backed recovery.

## Required integration

- Signed artifact manifest includes each executable module/handler digest, ABI, module/version identity, dependency closure and build provenance.
- Verify signature, signer role, revocation, ABI and digest before executable code can enter the handler table.
- Bind the exact verified artifact manifest digest into the generation ID and activation record.
- Persist or reconstruct the complete executable closure for recovery; reject missing artifacts before traffic admission.
- Test old/new generation races, rollback, failed activation and pruning after last lease release.

## Acceptance

A generation is admissible only when its control snapshot, executable artifact closure, handler table, policy/config and schema compatibility share one immutable verified identity. In-flight requests never cross generations. Missing, altered, revoked or ABI-incompatible executable bytes prevent publication and keep admission closed.
