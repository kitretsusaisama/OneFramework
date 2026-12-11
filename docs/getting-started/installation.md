---
doc_id: KELSON-DX-015
title: Installation
document_type: tutorial
domain: developer-experience

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - external-developer
  - engineering

classification: public

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196fa90b1cafc3ebcefda0243a5e8a0472ec

related_adrs:
  - ADR-0031
related_specs: []
related_packages:
  - keel
  - kelson-cli
related_requirements:
  - BR-0001
related_tests: []
related_evidence:
  - install/install.ps1
  - install/install.sh
  - rust-toolchain.toml
  - Cargo.toml
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Installation

**There is currently no supported installation channel for KELSON.** No binary,
no archive, no crate and no package manager distribution exists. This page
documents the only path that works today: building from source.

Every command below was executed while writing this page, and its real output is
included. Where a path does not work, that is shown too.

## 1. The honest status

| Channel | Status | Evidence |
|---|---|---|
| `crates.io` — `keel` | **not ours** | crates.io API returns an unrelated crate: "A Kubernetes client library for Rust", created `2018-09-05`, max version `0.0.1`, repository `github.com/aaronfriel/keel` |
| `crates.io` — `kelson` | **does not exist** | `https://crates.io/api/v1/crates/kelson` → HTTP **404**, `"crate \`kelson\` does not exist"` |
| `crates.io` — `kelson-cli` | **does not exist** | `https://crates.io/api/v1/crates/kelson-cli` → HTTP **404**, `"crate \`kelson-cli\` does not exist"` |
| `install/install.ps1` | **fails — no release exists** | see §2 |
| `install/install.sh` | **same defect** (not executed here — no POSIX shell available) | reads the same release manifest (§2) |
| GitHub Releases | **no release produced** | `docs/registry/releases.json` contains `"releases": []` and a note stating no release has ever been produced from this tree |
| From source | **partially works** | a prebuilt `target/k/debug/kelson.exe` exists and was used for every example in this directory; a *fresh* `cargo build -p kelson-cli` currently exits `101` because of in-flight edits (§3.2) |

The installer scripts are real, careful code — `install/install.ps1` verifies a
manifest signature, checks a SHA-256, and requires signed provenance before it
parses anything. They are simply pointed at a release channel that has never been
published.

## 2. Measured: the installer fails

```
PS> powershell -ExecutionPolicy Bypass -File install/install.ps1 -DryRun
install: fetching https://github.com/kitretsusaisama/kelson/releases/latest/download/install-manifest.json
install [!!]: download failed: https://github.com/kitretsusaisama/kelson/releases/latest/download/install-manifest.json
(The remote server returned an error: (404) Not Found.)
EXIT=1
```

That is the whole story of the installation channel: the URL the installer
resolves does not exist. Even `-DryRun` cannot proceed, because the dry run still
fetches the manifest it would have verified.

`install/install.sh` targets the same manifest through the same resolution
(`KELSON_RELEASE_BASE`), so it fails identically. It was **not executed here** —
this host is Windows and has no POSIX shell — so that statement is an inference
from the shared manifest path, not a measurement.

## 3. The from-source path (this is the only one that works)

### 3.1 Prerequisites

| Requirement | Version | Measured here |
|---|---|---|
| `rustc` | `1.92.0` (pinned by `rust-toolchain.toml:5`) | `rustc 1.92.0 (ded5c06cf 2025-12-08)` |
| `cargo` | matching | `cargo 1.92.0 (344c4567c 2025-10-21)` |
| `rustup` | any current | active toolchain `1.92.0-x86_64-pc-windows-msvc` |
| Target `wasm32-wasip1` | declared in `rust-toolchain.toml:10` | present (see `prerequisites.md`) |
| Python (docs tooling only) | 3.11+ | `Python 3.14.2` |
| Git | to clone | `git` present |

`rustup` installs the pinned toolchain automatically because
`rust-toolchain.toml` declares `channel = "1.92.0"`. You do not need to install
the version by hand.

### 3.2 Get the source and build the CLI

```powershell
git clone <this repository>
cd kelson_kf23_work

# The build writes into a local temp dir; keep the repo's disk usage bounded.
$env:TMP = "$PWD\.tmp\build"
$env:TEMP = $env:TMP

cargo build -p kelson-cli --offline --target-dir target/k
```

**Measured status: this command does not currently succeed.** At the time of
writing, the CLI crate is mid-refactor (task T2 is replacing the hand-rolled
argument dispatcher). The command exits **101**:

```
error[E0609]: no field `application_id` on type `ApplicationCompositionManifest`
   --> tooling\kelson-cli\src\lib.rs:555:25
error[E0599]: `CliOutput<serde_json::Value>` is not an iterator
   --> tooling\kelson-cli\src\lib.rs:946:6
error[E0282]: type annotations needed
   --> tooling\kelson-cli\src\lib.rs:946:11
error: could not compile `kelson-cli` (lib) due to 3 previous errors
BUILD_EXIT=101
```

`cargo check -p kelson-cli` fails with the same three errors. This is a
*working-tree* state, not the state at commit `4f97196`; the working tree carries
uncommitted edits to `tooling/kelson-cli/src/lib.rs`.

**What does work:** a prebuilt binary from a clean build is present at
`target/k/debug/kelson.exe` (5,108,224 bytes, `2026-12-10 00:39:14`). Every
command example in the rest of `docs/getting-started/` was executed against
**that** binary. If you are building from source today, expect to wait for T2 to
land before the CLI compiles.

`--offline` is deliberate: the workspace has a committed `Cargo.lock` and a warm
registry cache here. Without it, cargo may attempt to update the index and fail
in an air-gapped environment.

### 3.3 The binary

The binary lands at `target/k/debug/kelson.exe`. Note the `--target-dir target/k`:
the repository's default `target/` is large and shared, and using a separate
target directory keeps a from-source build from disturbing it.

### 3.4 Do not expect `cargo install`

`kelson-cli` is not published, so `cargo install kelson-cli` will fail with a
registry 404. `cargo xtask publish --dry-run` shows it is a workspace member
among 67 publishable ones, but nothing has been published:

```
publish: 67 crate(s) in dependency order, dry-run = true
```

## 4. What "installed" would mean once a release exists

Recorded here so the shape is not lost, not as an instruction:

1. `install/install-manifest.json` would be served from the release.
2. The installer verifies the manifest signature against a key in
   `KELSON_RELEASE_TRUST_DIR` before parsing it.
3. It verifies the archive SHA-256 and, by default, requires signed in-toto/SLSA
   provenance (`KELSON_REQUIRE_PROVENANCE`, which refuses to be disabled for
   HTTPS origins).
4. It installs to `%USERPROFILE%\.kelson\bin` and updates `PATH` unless
   `-NoPathUpdate`.

The schemas for all of that exist under `specs/release/`
(`install-manifest.schema.json`, `signature-envelope.schema.json`,
`sbom-policy.schema.json`, `channel-promotion.schema.json`). The schemas are
real; the artifacts are not.

## 5. What was not verified

| Claim | Status |
|---|---|
| "The installer works" | **No** — measured 404 |
| "`install.sh` fails identically" | **inferred**, not run (no POSIX shell on this host) |
| "A release archive verifies" | **No** — no release exists to verify |
| "`cargo install kelson-cli` works" | **No** — crate not published (404) |
| "A fresh from-source build works right now" | **No** — measured exit `101`, in-flight edits (§3.2) |
| "The build works on Linux/macOS" | **unverified** — only Windows x86_64 MSVC was available |

## Next

Continue to `prerequisites.md`, then `create-first-app.md`.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-10 | 1.0.0 | Every command in this page executed; installer failure and crates.io 404s measured |
