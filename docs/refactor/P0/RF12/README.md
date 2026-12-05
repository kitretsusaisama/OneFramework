# RF12 — Serving Generation and Executable Bundle Integration

**Status:** the signed executable-artifact manifest is **implemented** and the
handler-byte → generation binding is in place (RF12-001, green). The remaining
open work is host-side wiring of a `RuntimeGenerationArtifactPort` implementation;
the audit in "Still open" records why no in-tree impl is committed (no consumer,
not a small diff, no crate holds both needed edges) rather than leaving it as
untracked work.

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
closure on recovery is also unchanged. RF12-002/003 (cutover pinning and
prune-after-last-lease) are now qualified, below.

## Executed 2026-12-04 — cutover pinning and bundle pruning (RF12-002/003)

The concurrency/pruning property had registry-level coverage and one live HTTP
lane, but nothing asserted the *plane's* handler table — the thing that actually
holds the executable bundle. `prune_drained` can only be a safe gate if the
retired bundle is still there while a lease drains, and gone afterwards.

New test `runtime::serving::generation_cutover_tests::a_request_pins_its_handler_bundle_until_its_lease_drains`
(`crates/runtime/src/serving/mod.rs`), driven through `handle` so it can inspect
the private table:

1. A request enters on generation 1 and blocks inside the handler (pinned).
2. `publish_with_handlers` swaps in generation 2 with a **different handler for
   the same id**, so pinning cannot be satisfied by the route name alone.
3. A new request pins generation 2 and observes `"v2"`.
4. While generation 1 drains, `prune_drained()` returns 0 and
   `handlers` still contains generation 1's bundle — RF12-003, before.
5. The blocked request is released and completes on generation 1 with `"v1"` —
   RF12-002: one generation, one handler table, across the cutover.
6. `prune_drained()` now returns 1 and generation 1's bundle is gone — RF12-003,
   after.

The negative proof was run: making `prune_drained_ids` ignore the lease count
(`in_flight_count() == 0` → `true`) makes the test fail at step 4 with
`left: 1, right: 0` on "a live lease must block retirement", then the registry was
restored. Executed: `cargo test -p runtime --lib` → **16 passed**;
`cargo test -p runtime --features http --test live_serving_cutover_tests` →
**2 passed**.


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

**Why no implementation is committed here (audited 2026-12-04).** This is a
deliberate stop, not a forgotten task, and three independent checks say a
small in-tree impl would be dead code behind a real dependency cost:

1. **No consumer.** `DistributedServingReconciler` is the only taker of a
   `RuntimeGenerationArtifactPort`, and it has **zero construction sites** in the
   tree (`grep -rn DistributedServingReconciler` finds only the definition and
   the `lib.rs` re-export). A port impl would have nothing to wire into.
2. **The honest impl is not small.** `materialize` must return a real
   `ResolvedBehaviour` (a `RadixRouter` plus config/flags/policies) and a
   handler→bytes table with per-handler digests, derived from the actual bundle.
   That is a runtime-snapshot decoder, not a fetch wrapper, so it would not be
   the short honest diff the rest of RF12 was.
3. **The only crate with both edges is the demo host.** An impl needs
   `keel-runtime-control` (the trait, re-exported from `crates/runtime` types) and
   a store. `keel-deployment` owns `tuf.rs`/`install.rs` but has **no**
   `keel-runtime-control` edge; `keel-runtime-control` has no `adapters` edge
   (that is the D-62 budget, and the RF11 lesson: a new dev-edge on a lower crate
   costs ~230 MB of WP-CACHE headroom). Only `examples/keel-host-demo` holds both,
   and the demo host is not the shipped serving plane.

So the gap is real and correctly stated: an operator enabling
`fleet-trust-enforcement` must supply the port. What RF12 *did* close is the
pressable half — `verify_signed` refuses altered/unsigned/missing handler bytes
with an intact-set control, and its digest is bound into the generation ID
(56 passed, `serving-bridge,fleet-trust-enforcement`).

## Required integration

- Signed artifact manifest includes each executable module/handler digest, ABI, module/version identity, dependency closure and build provenance.
- Verify signature, signer role, revocation, ABI and digest before executable code can enter the handler table.
- Bind the exact verified artifact manifest digest into the generation ID and activation record.
- Persist or reconstruct the complete executable closure for recovery; reject missing artifacts before traffic admission.
- Test old/new generation races, rollback, failed activation and pruning after last lease release.

## Acceptance

A generation is admissible only when its control snapshot, executable artifact closure, handler table, policy/config and schema compatibility share one immutable verified identity. In-flight requests never cross generations. Missing, altered, revoked or ABI-incompatible executable bytes prevent publication and keep admission closed.
