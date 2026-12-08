---
doc_id: KELSON-BUILD-001
title: Build, Release and Supply Chain
document_type: index
domain: build-release

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - operations
  - security

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs:
  - ADR-0034
related_specs: []
related_packages:
  - release
  - build
  - keel-integrity
related_requirements:
  - BR-0003
  - REQ-0004
  - REQ-0005
related_tests:
  - the_sbom_digest_is_derived_from_the_shipped_bytes
  - an_archive_outside_the_supported_matrix_is_fatal
related_evidence:
  - specs/release/release-manifest.schema.json
  - specs/release/sbom-policy.schema.json
  - conformance/evidence/release-evidence.json
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Build, Release and Supply Chain

How KELSON artefacts are built, signed, attested and verified â€” and the fact
that no release has ever been produced from this tree.

## 1. Executive summary

The supply-chain machinery is unusually complete for a pre-1.0 project: schemas
for the release manifest, SBOM policy, signature envelope and install manifest;
provenance generation; signature verification; a one-crate fusion step; and
structural tests that already exist.

**No release has been produced.** `docs/registry/releases.json` is empty by
design, because producing an entry requires artefacts that do not exist.

## 2. The distribution model

`claims.toml:one-crate-distribution`:

> The release ships exactly one crate: the publishable closure is flattened into
> a single `kelson` package and a fresh fuse must match the staging byte for byte.

Mechanism: `cargo xtask fuse` writes `target/fuse/kelson`. `just fuse-check`
verifies a fresh fuse matches staging byte for byte â€” a determinism gate.
`just fuse-verify` then compiles the fused crate, because "rustc is the only
proof the fusion rewrites are correct" (justfile).

That two-step is the right design: determinism proves the packager is
repeatable; compilation proves the rewritten tree is valid.

## 3. Release evidence chain

`claims.toml:release-evidence-chain` states that a published release's evidence
chain verifies: the manifest, the SBOM it names by digest, every archive, and
the provenance statement that names them.

| Artifact | Schema | Present |
|---|---|---|
| Release manifest | `specs/release/release-manifest.schema.json` | schema yes, instance no |
| Install manifest | `specs/release/install-manifest.schema.json` | schema yes, instance no |
| SBOM policy | `specs/release/sbom-policy.schema.json` | yes |
| Signature envelope | `specs/release/signature-envelope.schema.json` | yes |
| Channel promotion | `specs/release/channel-promotion.schema.json` | yes |
| Uninstall ownership | `specs/release/uninstall-ownership.schema.json` | yes |

Six schemas, zero instances. The schemas are the contract; nothing has been
produced under it.

## 4. Fail-closed release rules

Two claims define what must refuse:

| Claim | Rule |
|---|---|
| `install-manifest-is-fail-closed` | A manifest exists only when every supported target has its archive; an archive for an unsupported target refuses the release |
| `sbom-digest-is-derived` | The SBOM digest is derived from the shipped bytes, never trusted from the caller |

Both name tests (`an_archive_outside_the_supported_matrix_is_fatal`,
`the_sbom_digest_is_derived_from_the_shipped_bytes`) and both tests exist in
source. Neither is recorded as having run.

The second is the more important: trusting a caller-supplied digest would make
the whole chain ornamental.

## 5. Signing and provenance

| Component | Where |
|---|---|
| Signature envelope schema | `specs/release/signature-envelope.schema.json` |
| Provenance generation | `xtask/src/provenance.rs` |
| SBOM generation | `xtask/src/sbom.rs` |
| Signature verification | `platform/keel-integrity` |
| Ed25519 | `ring`, direct dependency (`ADR-0034`) |
| Installer verification | `xtask/src/install_verify.rs`, `install/` |

`claims.toml:attestation-signature-verification` states a release's provenance
is signed and the installer verifies it.

**`SOURCE_PRESENT`. No signed release exists to verify.**

## 6. Build provenance of this checkout

This is worth stating plainly. `target/release` contains **1.76 GB across 4,302
files**. No record binds that output to a commit, a toolchain or a command.

Therefore:

- the build output may not correspond to the current source;
- it cannot be used as evidence that anything compiles;
- it should not be shipped.

`cargo xtask zero-build-trace` exists to prove a no-rebuild claim, and cites
`AGENTS.md Â§2.3` â€” a file not present in this tree
(`docs/refactor/P0/RF02/MISSING-AUTHORITY-REFERENCES.md` records this).

## 7. CI

Six workflows exist: `kf00-integrity`, `kf02-contracts`, `kf15-release-gates`,
`kf20-production-qualification`, `kf21-native-evidence-qualification`,
`kf22-tpm2-qualification`.

They invoke Python source guards. They do **not** invoke `just`, `tools/ci/*`,
`cargo xtask`, rustdoc or any documentation validator.

So `just verify`, `just fuse-check`, `just deny` and every `tools/ci/*.sh` gate
are defined and unexecuted by CI. `tools/ci/adr-index.sh` in particular gates on
a file that does not exist.

## 8. Failure modes

| Failure | Expected | Verified |
|---|---|---|
| Fusion is non-deterministic | `fuse-check` fails | No |
| Fused tree does not compile | `fuse-verify` fails | No |
| Archive for an unsupported target | Release refused | Test exists, unrun |
| Caller supplies an SBOM digest | Ignored; derived instead | Test exists, unrun |
| Signature forged | Installer verification fails | Test exists, unrun |
| Provenance names a missing subject | Chain verification fails | Test exists, unrun |

## 9. Known limitations

1. No release has been produced; the entire chain is untested end to end.
2. `target/release` has unknown provenance.
3. No CI workflow runs any build or release gate.
4. `ADR-0034` has no document.
5. Reproducibility beyond fusion determinism (compiler version, path, timestamp
   normalisation) is not attempted.

## 10. Open risks

| Risk | Severity |
|---|---|
| Supply-chain claims are all `SOURCE_PRESENT`, none verified | High |
| 1.76 GB of untraceable build output in the tree | Medium |
| No CI runs the release gates | High |
| No owner | High |

## 11. Acceptance criteria

- [ ] `just fuse-check` passes â€” fusion is byte-deterministic
- [ ] `just fuse-verify` compiles the fused crate
- [ ] A first release produces manifest + SBOM + archives + provenance + signature
- [ ] The installer verifies a real signed release
- [ ] A forged signature is refused, test recorded
- [ ] Release gates run in CI
- [ ] An owner assigned

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Authored from `justfile`, `xtask/`, `specs/release/` at `7bf91e3` |
