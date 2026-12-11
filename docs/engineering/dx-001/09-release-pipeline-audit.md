---
doc_id: KELSON-BUILD-002
title: "DX-001 09 — Release Pipeline Audit"
document_type: audit-report
domain: build-release

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - release-engineering
  - engineering
  - architecture

classification: internal

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196

related_adrs: []
related_specs:
  - specs/release/install-manifest.schema.json
related_packages: []
related_requirements:
  - RFC-DX-001
related_tests: []
related_evidence:
  - conformance/evidence/release-evidence.json
  - .github/workflows/kf15-release-gates.yml
related_releases: []

implementation_status: NOT_RUN
review_cycle: on-change
---

# DX-001 09 — Release Pipeline Audit

RFC §26 requires a release pipeline that fails closed when mandatory evidence is
missing. This page records whether one exists and whether it has ever run.

## The short answer

The **machinery exists** and is unusually thorough. The **pipeline has never
produced a release**, and the artifacts that would prove one are absent.

## What exists

| Component | Path | State |
|---|---|---|
| Release manifests (6 JSON schemas) | `specs/release/*.schema.json` | present, unexercised |
| Install manifest model + validator | `platform/keel-deployment/src/install.rs` | real code, unit-tested |
| Signature verification | `platform/keel-integrity/src/signature.rs`, `install/verify-release-signature.py` | real code, never run against a real artifact |
| Trust root | `trust/release-signing.toml` | present; no key material |
| Installers | `install/install.ps1`, `install/install.sh` (14 KB each) | never executed |
| Installer test harness | `install/tests/run.sh` (17 KB) | never executed |
| SBOM generator | `xtask/src/sbom.rs` | never run |
| Provenance generator | `xtask/src/provenance.rs` | never run |
| Single-crate fusion | `xtask/src/fuse.rs` → `target/fuse/kelson` | **never run**; directory does not exist |
| Release gate workflow | `.github/workflows/kf15-release-gates.yml` | never executed |

## What is absent

| Artifact | Status |
|---|---|
| A tagged release | **none** — verified: `xtask semver` skips loudly before the first `kelson/platform-v*` tag |
| A built artifact (binary, archive, installer) | **none** |
| A signature over anything | **none** |
| An SBOM file | **none** |
| A provenance record | **none** |
| A published crate | **none** — `kelson` and `kelson-cli` do not exist on crates.io |
| A published package | **none** |

Note on the name: a crate called `keel` **does** exist on crates.io, but it is an
unrelated 2018 Kubernetes client (max version `0.0.1`). Publishing a framework
under that name would collide with it. That is a naming decision the programme
must make before any release, and it is not recorded anywhere in the tree.

## The circular dependency at the centre of the release path

`xtask/src/fuse.rs` builds a flattened single-crate distribution at
`target/fuse/kelson`. `conformance/upgrade-fixture/Cargo.toml` depends on it **by
registry version**:

```toml
kelson = { version = "=0.0.9" }
```

So the upgrade-compatibility fixture — the thing that would prove an application
can move between framework versions — cannot build until a `kelson` package has
been published, and no package has been published. The compatibility gate is
therefore untestable in principle until the release path works once.

This is worth naming precisely because it is easy to misread as "the fixture
fails". The fixture is correct; the prerequisite is missing.

## The release-tag validator defect (historical, fixed)

Worth recording because it shows the pipeline was never exercised: `validate()` in
`keel-deployment/src/install.rs` applied a path-segment predicate to the git tag,
and the project's own tag convention is `kelson/platform-v0.1.0`, which contains
`/`. **Every tag the project would actually produce was rejected.** It was found
and fixed during the November build triage by splitting the predicate in two.
A pipeline that had ever run once would have found this in minutes.

## Workflow inventory

| Workflow | Purpose | Ran here |
|---|---|---|
| `kf00-integrity.yml` | repository integrity preflight | no |
| `kf02-contracts.yml` | contract gates | no |
| `kf15-release-gates.yml` | release gating | no |
| `kf20-production-qualification.yml` | production qualification | no |
| `kf21-native-evidence-qualification.yml` | native evidence | no |
| `kf22-tpm2-qualification.yml` | TPM2 attestation | no |

All six are `NOT_RUN`. There is no CI runner in this environment. The workflows
are policy expressed as YAML; whether they are correct is unknown.

## What a first honest release requires

Ordered by dependency:

1. **Decide the package name.** `keel` is taken on crates.io. This is a human
   decision with legal/branding weight and blocks publication.
2. **Run `xtask fuse`** and make `target/fuse/kelson` exist and compile.
3. **Produce one artifact** — a binary or an archive — with a SHA-256.
4. **Sign it** with real key material (currently: none).
5. **Generate SBOM and provenance** from that build.
6. **Run `install/tests/run.sh`** against the artifact.
7. Only then does `conformance/upgrade-fixture` become testable.

Steps 2–3 are achievable in principle. Steps 4–5 are `BLOCKED` here: no signing
key exists and no signing toolchain is installed.

## Status

`NOT_RUN`. The release path is fully specified and partially implemented, and it
has never executed end to end. RFC §26's "fail closed when mandatory evidence is
missing" is satisfied by construction today, in the trivial sense that there is no
evidence and no release.
