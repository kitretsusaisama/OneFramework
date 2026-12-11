---
doc_id: KELSON-DX-016
title: Prerequisites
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

related_adrs: []
related_specs: []
related_packages:
  - keel
  - kelson-cli
related_requirements:
  - BR-0001
related_tests: []
related_evidence:
  - rust-toolchain.toml
  - Cargo.toml
  - docs/compatibility/README.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Prerequisites

What you need installed to build and run a KELSON application, measured on the
reference host rather than copied from an aspirational list.

Every version below came from running the tool on **2026-12-10**. Where a tool is
missing, that is measured too, because "optional" and "absent" are different
things.

## 1. Required: the Rust toolchain

| Requirement | Declared in | Measured on this host |
|---|---|---|
| `rustc` **1.92.0** | `rust-toolchain.toml:5` | `rustc 1.92.0 (ded5c06cf 2025-12-08)` — exit `0` |
| `cargo` **1.92.0** | inherits the pinned toolchain | `cargo 1.92.0 (344c4567c 2025-10-21)` — exit `0` |
| MSRV floor `1.92` | `Cargo.toml` `[workspace.package].rust-version` | matches the pin |
| `rustfmt` | `rust-toolchain.toml:7` | installed |
| `clippy` | `rust-toolchain.toml:7` | installed |
| target `wasm32-wasip1` | `rust-toolchain.toml:10` | installed |

You do not install these by hand. `rust-toolchain.toml` pins the channel and
components, so `rustup` materialises them the first time you run `cargo` in the
repository. Measured:

```powershell
PS> rustup show active-toolchain
1.92.0-x86_64-pc-windows-msvc (overridden by '…\kelson_kf23_work\rust-toolchain.toml')
```

The word "overridden" is the point: the pin in the repository is what selects the
toolchain, not a global default.

### 1.1 Installed targets — an environment detail worth knowing

```powershell
PS> rustup target list --installed
wasm32-unknown-unknown
wasm32-wasip1
x86_64-pc-windows-msvc
```

`rust-toolchain.toml` declares **only** `wasm32-wasip1`. `wasm32-unknown-unknown`
is also present on this host, but nothing in the repository asks for it. If you
are reproducing a build, expect `wasm32-wasip1` to be the target that matters.

Installed components, measured:

```powershell
PS> rustup component list --installed
cargo-x86_64-pc-windows-msvc
clippy-x86_64-pc-windows-msvc
llvm-tools-x86_64-pc-windows-msvc
rust-std-wasm32-unknown-unknown
rust-std-wasm32-wasip1
rust-std-x86_64-pc-windows-msvc
rustc-x86_64-pc-windows-msvc
rustfmt-x86_64-pc-windows-msvc
```

## 2. Required: supporting tools

| Tool | Why | Measured |
|---|---|---|
| `git` | to obtain the source | `git version 2.45.2.windows.1` — exit `0` |
| Python 3.11+ | repository documentation and gate tooling (`tools/docs/`, `tools/dx001/`) | `Python 3.14.2` — exit `0` |

Python is not needed to build a KELSON application. It is needed to run the
repository's own gates, and `python tools/docs/validate_metadata.py` is the
command the governance pages in `specs/public-api/` lean on.

## 3. Optional: repo automation

These are used by the repository's gates and by `justfile` recipes. None is
required to compile the framework or run a generated app.

| Tool | Status on this host | Version |
|---|---|---|
| `just` | **present** | `just 1.40.0` |
| `cargo-deny` | **present** | `cargo-deny 0.19.8` |
| `cargo-nextest` | **present** | `cargo-nextest 0.9.152 (26ebeda79 2026-11-13)` |
| `cargo-audit` | **present** | `cargo-audit-audit 0.22.2` |
| `cargo-semver-checks` | **ABSENT** | `cargo semver-checks` → `error: no such command`, exit `101` |

The absence of `cargo-semver-checks` has a direct consequence documented in
`docs/API-STABILITY.md`: `cargo xtask semver` skips when the tool is missing, and
prints `semver [SKIP] … This is NOT a pass`. That skip was observed in this
session — see `specs/public-api/PUBLIC-API-POLICY.md` §4.

## 4. NOT available on this host — and why it matters

The framework has adapters for several external services. **None of the servers
is installed here**, which means anything that needs a live engine is out of
reach for a getting-started walkthrough.

| Service | Needed for | Measured |
|---|---|---|
| Docker | containerised PostgreSQL/MySQL/Redis/MinIO | **ABSENT** — `docker` not found |
| PostgreSQL (`psql`) | the `postgres` adapter, `database/migrations/` | **ABSENT** |
| MySQL (`mysql`) | the `mysql` adapter, `database/migrations-mysql/` | **ABSENT** |
| Redis (`redis-server`) | cache driver | **ABSENT** |
| MinIO | S3-compatible object storage | **ABSENT** |

Consequences you will hit in `create-first-app.md`:

1. The generator writes an `application.toml` that requests
   `keel.persistence.postgres` and a `DATABASE_URL` — but the generated app does
   not actually connect to it (see that page).
2. Any example requiring `DATABASE_URL` is **BLOCKED** here, not failed. It has no
   engine to talk to.
3. `cargo xtask migration-pairs` and the RLS gates need a database and were not
   run.

There is also **no Linux host**: this is Windows x86_64 MSVC, WSL has no distro
installed, and no POSIX shell is available. `install/install.sh` could not be
executed for that reason.

## 5. Disk and the build directory

A from-source build of this workspace is large. Two settings keep it bounded and
are used throughout `docs/getting-started/`:

```powershell
$env:TMP  = "$PWD\.tmp\build"
$env:TEMP = $env:TMP
cargo build -p kelson-cli --offline --target-dir target/k
```

- `--target-dir target/k` keeps artifacts out of the shared `target/`.
- `--offline` is required in an air-gapped environment; the workspace has a
  committed `Cargo.lock`.

Measured free space during this session: **1.39 GB**, down from ~3.2 GB while
building a generated application. A build of a generated app alone consumed
roughly **0.31 GB**. Budget accordingly — `target/k/debug` alone is about
**0.73 GB**.

## 6. What was not verified

| Claim | Status |
|---|---|
| "The repository builds on Linux or macOS" | **unverified** — only `x86_64-pc-windows-msvc` was available |
| "A fresh `cargo build -p kelson-cli` succeeds" | **No** — measured exit `101` at the time of writing, because of in-flight edits; see `installation.md` §3.2 |
| "Installed targets match `rust-toolchain.toml`" | **they do not, entirely** — an extra target (`wasm32-unknown-unknown`) is present but not requested |
| `cargo nextest --version` / `cargo audit --version` exit codes | **not reliable** as measured — the versions printed, but the pipeline's exit code was an artifact of early pipe closure (`Select-Object -First 1`), so only presence and version are claimed, not success codes |

## Next

Continue to `create-first-app.md`.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-10 | 1.0.0 | Every version and presence check executed on the reference host |
