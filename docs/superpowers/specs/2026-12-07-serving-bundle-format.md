# Serving Bundle Format — Design Note

Status: **PARTIAL — type + producer implemented; consumer port pending.** Date: 2026-12-07
Binds to: `2026-12-06-l15-distributed-platform-reconciliation.md` §3 gap 1;
`docs/architecture/KF18-DISTRIBUTED-SERVING-ACTIVATION.md` §4.

**Implemented (2026-12-07):** `ServingBundle` lives in
`platform/keel-runtime-data-plane/src/bundle.rs` (class `foundation`, so both the
application-class reconciler and the enterprise-class producer may read it — the matrix
forbids either from depending on the other). Its `validate()` checks internal consistency
only; it does **not** verify bytes. `assemble_serving_bundle` in
`platform/keel-deployment/src/serving_bundle.rs` computes every digest from files on disk —
`artifact_digest` for the wasm and sidecar, `keel_registry::route_cache_path` for the route
artifact, `manifests_hash` and `PackageIndex::module_pins` for the snapshot — and refuses
escaping paths via `resolve_contained`. Three tests each side.
**Still missing:** the consumer `RuntimeGenerationArtifactPort` that reads a bundle and
produces `VerifiedRuntimeArtifact` + `MaterializedRuntimeGeneration`. That is Task 4, and it
can only be written against a host that enables `serving-bridge`.

## 1. Why this exists

The KF18 reconciler needs one artifact it can fetch, verify, hash and publish for an exact
KF17 generation. Three inputs must agree, and today nothing binds them:

| Input | Owner | Bound to the generation today? |
|---|---|---|
| Executable bytes (`.wasm`) | `keel-registry::WasmModuleEntry.path` | No |
| Reviewed sidecar `ModuleManifest` | `WasmModuleEntry.manifest` | No |
| `RuntimeSnapshot` (routes/config/flags/policy/module pins) | `keel-runtime-data-plane` | Only at publication |

The reconciler hashes the snapshot itself and refuses a generation whose
`snapshot.generation != identity.generation`; the RF12 manifest binds bundle digests; the
serving plane binds the published `GenerationId`. Each seam is checked, but there is no
single artifact that says "these three files ARE generation N" before any of those checks
run. That artifact is the serving bundle.

## 2. The format

```
ServingBundle (canonical JSON, one file per generation)
├── generation: RuntimeGenerationRef        // {generation: u64, sha256: <manifest digest>}
├── artifact:   content address             // sha256 of the .wasm bytes
│   ├── path        (root-relative, contained)
│   └── sha256
├── manifest:   content address             // reviewed sidecar ModuleManifest
│   ├── path        (root-relative, contained)
│   └── sha256
├── snapshot:   RuntimeSnapshot             // exactly the type the plane publishes
├── abi:        String                      // host ABI this bundle targets
└── attestation: Option<content address>    // detached signature over the bundle itself
```

Rules, all mechanically checkable:

1. `generation.sha256` MUST equal the `RuntimeGenerationRef` the KF17 head committed.
2. `artifact.sha256` MUST be recomputed from the bytes; a copied value is refused.
3. `manifest.sha256` likewise; and the sidecar's own `name`/`version` MUST equal the index entry.
4. `snapshot.generation.value()` MUST equal `generation.generation`
   (already enforced by the reconciler — kept here so the bundle cannot even be built wrong).
5. `abi` MUST equal the consuming host's ABI. A bundle is not portable across ABI versions.
6. If an attestation is present it MUST verify against the trust root for the
   `executable-artifact` role, over the bundle's canonical bytes.

## 3. What it deliberately does not contain

- **No secrets, no keys.** Key material stays in `SecretProvider` / KMS.
- **No absolute paths.** Same containment rule as `keel-registry` (`resolve_contained`).
- **No executable closure duplication.** `ExecutableArtifactManifest.dependency_closure`
  already carries that; the bundle references the manifest, it does not restate it.
- **No timestamps.** A bundle is content-addressed; time lives in the activation record.

## 4. Where it lives

The type belongs in `platform/keel-runtime-control`, beside
`RuntimeGenerationArtifactPort`. That crate already depends on `keel-runtime-data-plane`
(required) and `keel-contracts` (under `serving-bridge`), so `RuntimeSnapshot` and
`RuntimeGenerationRef` need no new edge. The bundle type itself must therefore carry
**paths and digests only** — it must not import `keel-registry`'s `WasmModuleEntry`, which
is not a dependency of the crate today; the producer in `keel-deployment` (which *does*
depend on `keel-registry`) resolves index entries into the bundle. The *producer* belongs in
`platform/keel-deployment`, which already has `ReleaseManifest`, `verify_artifacts` and the
caching layer.

## 5. What it unblocks

With a bundle format, `RuntimeGenerationArtifactPort` becomes mechanical:

```
fetch_and_verify(target) → read bundle → recompute both digests → verify attestation
                        → check abi + generation → VerifiedRuntimeArtifact
materialize(artifact)   → read .wasm bytes + sidecar → WasmHost::prepare
                        → keel_wasm::handlers(plugin) → ServingHandler table
                        → (plugin.commit() ONLY after the plane publishes)
```

`keel_wasm::handlers` already exists and `examples/keel-host-demo` uses it in production, so
the second half is wiring, not invention.

## 6. Do not build this yet if

No producer exists. Until `keel-deployment` emits a bundle, the type would be scaffolding
with no caller — exactly the pattern the Ponytail rule forbids. The honest order is:

1. **decide the format** (this note),
2. **implement the producer** in `keel-deployment` (it can be exercised by a test that
   builds a bundle from the real `adapters/*`-style fixtures),
3. **then** implement the port against it.

Claiming a production verifier before step 2 would be a test that verifies its own fixture.

## 7. Open questions for the maintainer

1. Is one bundle per *generation*, or per *(generation, host ABI)*? The note assumes the
   latter (`abi` is a field), because a `.wasm` built for one ABI must not serve another.
2. Does the attestation cover the bundle, the manifest, or both? The note assumes the bundle
   (which content-addresses the manifest), so one signature covers the whole set.
3. Should `RuntimeSnapshot` be *inside* the bundle (as written) or referenced? Inside, so a
   generation cannot be published with routes/config from a different activation.
