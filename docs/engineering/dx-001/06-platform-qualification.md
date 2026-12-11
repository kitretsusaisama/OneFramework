---
doc_id: KELSON-QA-004
title: "DX-001 06 — Platform Qualification"
document_type: audit-report
domain: quality

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - platform
  - architecture

classification: internal

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196

related_adrs: []
related_specs: []
related_packages:
  - kelson-cli
related_requirements:
  - RFC-DX-001
related_tests: []
related_evidence:
  - .github/workflows/
related_releases: []

implementation_status: NOT_RUN
review_cycle: on-change
---

# DX-001 06 — Platform Qualification

RFC §14 makes Windows and Linux equally mandatory and forbids treating either as
a compile-only target. This page records what could actually be executed, and
what could not, on the host this session ran on.

## The host

| Property | Value |
|---|---|
| Target triple | `x86_64-pc-windows-msvc` |
| Toolchain | `rustc 1.92.0`, pinned by `rust-toolchain.toml` |
| Components | `rustfmt`, `clippy` |
| Targets installed | `wasm32-wasip1` |
| Linux execution | **none** — `wsl --list --quiet` returns no distributions; `wsl -- uname -a` reports "no installed distributions" |
| Container runtime | **none** — `docker` not on `PATH`, no listener on any container port |
| Databases | **none** — no `psql`, `postgres`, `mysql`, `mysqld`, `redis-server`, `minio`, `sqlite3`; nothing listening on 5432/3306/6379/9000 |
| Signing tools | **none** — no `signtool`, no `openssl` |

## Windows

| Requirement | Status | Evidence |
|---|---|---|
| Clean build | **PASS** | `cargo check -p kelson-cli --target-dir target/k` → exit 0 |
| CLI executes | **PASS** | `kelson new`, `about`, `doctor`, `explain`, `make:*` all execute |
| Tests run | **PASS** | `cargo test -p kelson-cli` → 20 passed, 0 failed |
| Generated app compiles | **PASS** | `cargo build --offline` in the generated dir → exit 0 |
| CLI installs from a package | **NOT_RUN** | No package has been produced |
| Installer upgrade / uninstall | **NOT_RUN** | No installer has ever run |
| Signing / Defender behaviour | **NOT_RUN** | No signed artifact exists |
| Long paths, file locks, junctions, console encoding | **NOT_RUN** | No test exercises them |
| Clean-machine installation | **NOT_RUN** | No distribution to install |

Windows is a **working build and test host** and is **not a qualified
distribution target**. Those are different claims.

## Linux

Everything in RFC §14.3 is `BLOCKED`.

| Requirement | Status |
|---|---|
| Supported distributions | **BLOCKED** — no Linux host |
| Signal handling, process groups | **BLOCKED** |
| Filesystem permissions, ownership | **BLOCKED** |
| Atomic rename, symlinks | **BLOCKED** |
| Service manager integration | **BLOCKED** |
| Package install / upgrade / rollback | **BLOCKED** |
| Container behaviour | **BLOCKED** |

The reason is environmental, not a defect: this session ran on one Windows
machine. It is recorded as **BLOCKED with the environment stated**, not as a
failure of the code and not as a silence.

## CI workflows present, unexecuted

Six workflows exist under `.github/workflows/`:

```
kf00-integrity.yml                    kf20-production-qualification.yml
kf02-contracts.yml                    kf21-native-evidence-qualification.yml
kf15-release-gates.yml                kf22-tpm2-qualification.yml
```

None of them ran in this session — there is no CI runner here — and none of them
can run on a Linux target in this environment. Whether they are correct is
therefore **unknown**, which is a different statement from "they pass".

## The CI gap this exposes

RFC §21 requires a Windows qualification pipeline with 16 stages: build CLI,
generate application, compile it, run generated tests, start HTTP, health check,
database tests, process termination, package, install, upgrade, uninstall, verify
signatures and checksums. Of those 16, this session performed stages 1–5 and 7
(build CLI, run unit tests, generate, compile, run tests, health check) as manual
commands. The remaining stages need artifacts and infrastructure that do not
exist.

## What must be true before any platform claim

1. A generated application that depends on the facade builds and serves on the
   target. (Windows: in progress. Linux: unmeasurable here.)
2. The CLI ships as an installable artifact with a checksum and a signature.
3. Install, upgrade and uninstall are each tested on a clean machine.
4. `wasm32-wasip1` guest modules build and load on the target.
5. The platform's path, permission, signal and encoding behaviours are exercised
   by a test, not assumed.

## Status

`NOT_RUN` for the qualification claims. Windows build/test execution is
`MEASURED`; Linux is `BLOCKED` by environment; installer, signing and
clean-machine qualification are `NOT_RUN` because no artifact exists.
