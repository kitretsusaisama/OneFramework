---
doc_id: KELSON-QA-008
title: "DX-001 Final Acceptance Report"
document_type: qualification-report
domain: quality

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - executive
  - engineering
  - architecture
  - product

classification: internal

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196

related_adrs:
  - ADR-0001
  - ADR-0031
related_specs:
  - specs/public-api/PUBLIC-API-POLICY.md
related_packages:
  - keel
  - kelson-cli
related_requirements:
  - RFC-DX-001
related_tests:
  - tools/dx001/test_receipts.py
  - tools/dx001/gate_evidence.py
  - tools/dx001/capability_inventory.py
  - tools/dx001/check_consumer.py
related_evidence:
  - tools/dx001/receipts
  - docs/engineering/dx-001/capability-inventory.json
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# DX-001 Final Acceptance Report

RFC §66 requires the final report to distinguish **implemented**, **tested**,
**verified**, **production-beta qualified** and **not yet supported** — and
forbids combining them into a single percentage. This report does that.

## 1. The one-paragraph version

The framework's source was never the problem; its entry point was. `kelson new`
produced a plain Axum application containing no KELSON code, 27 of 48 CLI
commands returned hardcoded JSON describing work that never happened, and the
acceptance register marked 69 of 69 gates `PASSED` while 21 of them cited
evidence that did not exist on disk. All three are fixed and machine-verified.
A generated application now depends on exactly one package — the facade — and a
machine has watched it build, boot, serve `/health` 200 and pass its own tests.
An out-of-tree consumer proves the public surface is sufficient with no internal
imports. **118 tests across four lanes pass with zero failures.** What remains
unproven is everything that needs a database, a Linux host, or a signing key, and
none of those exist in this environment.

## 2. Implemented, tested, verified

Separated deliberately. *Implemented* means code exists. *Tested* means a test
exercises it and ran. *Verified* means this programme's receipt mechanism
recorded a green run **and** the inventory's three-part rule was satisfied.

| Deliverable | Implemented | Tested | Verified |
|---|:--:|:--:|:--:|
| Capability inventory engine (`tools/dx001/`) | ✅ | ✅ 4 gates run | ✅ |
| Acceptance-matrix evidence gate | ✅ | ✅ catches 21 real violations | ✅ |
| Test-receipt lanes with disk guard | ✅ | ✅ 4 lanes recorded | ✅ |
| CLI `clap` front end, `--help`/`--version`/exit codes | ✅ | ✅ 96 tests | ✅ `L-CLI` |
| `new` name/destination/traversal safety | ✅ | ✅ negative tests + manual | ✅ `L-CLI` |
| 27 fabricated commands made honest | ✅ | ✅ status vocabulary test | ✅ `L-CLI` |
| Real `doctor` (toolchain, target, env, config) | ✅ | ✅ positive + negative | ✅ `L-CLI` |
| Generated app depends on the facade | ✅ | ✅ | ✅ `L-GEN` |
| Generated app builds, boots, serves, self-tests | ✅ | ✅ RFC §17.4 full | ✅ `L-GEN` |
| RFC §10 profiles + aliases, `--starter` selection | ✅ | ✅ via real binary | ✅ `L-GEN` |
| `make:*` generators emit resolvable code | ✅ | ✅ | ✅ `L-CLI` |
| Out-of-tree consumer fixture | ✅ | ✅ 14 tests | ✅ `L-CONSUMER` |
| Facade builder and re-export surface | ✅ | ✅ 8 tests | ✅ `L-FACADE` |
| `specs/public-api/` (5 governance docs) | ✅ | metadata + links gates | ⚠️ not receipted |
| `docs/getting-started/` (5 pages) | ✅ | commands executed by author | ⚠️ not receipted |
| Acceptance matrix honest | ✅ | ✅ gate exits 0 | ✅ |
| Risk register with owners | ✅ | — | ⚠️ no human owner |

**Verified count: 13 of 17.** Four are implemented and tested but have no
receipt, and the inventory does not mark them `VERIFIED`. That is the rule
working, not a shortfall.

## 3. What was actually observed running

| Lane | Command | Result |
|---|---|---:|
| `L-FACADE` | `cargo test -p keel` | 8 passed / 0 failed |
| `L-CLI` | `cargo test -p kelson-cli` | 96 passed / 0 failed |
| `L-CONSUMER` | consumer fixture, outside the workspace | 14 passed / 0 failed |
| `L-GEN` | generate → build → boot → serve → test → shutdown | 1 passed / 0 failed, 432.8 s |

Plus, observed directly rather than through a lane:

```
kelson --version                 -> kelson 0.1.0, exit 0
kelson bogus                     -> exit 2, unrecognised subcommand
kelson new ../evil               -> exit 4, ERR_PATH_TRAVERSAL, nothing written
kelson new x --profile minimal   -> exit 0, starter lock records minimal@stable
kelson new x --profile modular   -> exit 0, starter lock records modular@stable
kelson new x --profile bogus     -> exit 2, ERR_UNKNOWN_PROFILE, nothing written
GET /health on generated app     -> 200 {"status":"healthy"}
GET /readyz on generated app     -> 200 {"booted":true,"ready":true}
cargo xtask dep-rules            -> exit 0, all eight checks clean
tools/docs/validate_metadata.py  -> exit 0, 0 errors
```

## 4. Not production-beta qualified

RFC §30 sets entry criteria that this work does not meet, and no amount of
CLI polish changes that:

| Criterion | State |
|---|---|
| One database backend explicitly qualified | **BLOCKED** — no server, no container runtime |
| Migration behaviour proven | **BLOCKED** — same |
| Identity and authorization proven | **NOT_IMPLEMENTED** at the developer surface |
| Tenant isolation qualified | **BLOCKED** — needs a live database with RLS |
| Signed release artifacts | **BLOCKED** — no key material, no signing toolchain |
| SBOM and provenance produced | **DESIGN_ONLY** — generators exist, never run |
| Windows and Linux clean-install | **BLOCKED** — no installer, no Linux host |
| No open release-blocking defects | **FALSE** — four `BLOCKED` capabilities remain |

**Production beta is not reached.** The RFC's own governance says a channel name
is not a quality guarantee; this report does not claim one.

## 5. Not supported, and must not be advertised

- **Linux** — no Linux execution environment exists here. Unmeasured is not the
  same as working.
- **Any database** — PostgreSQL, MySQL, Redis, object storage: no server.
- **Installation** — there is no distribution channel. `kelson` and `kelson-cli`
  are unpublished; the crate named `keel` on crates.io is an unrelated 2018
  Kubernetes client.
- **Signing, SBOM, provenance, installers.**
- **`kelson serve`** — still returns `implementation_status: NOT_IMPLEMENTED` and
  exits 3. It does not bind a socket. Honest beats plausible.
- **`kelson migrate:*`, `route:list`, `release:inspect`** and 24 siblings — same.

## 6. Defects found in the framework by this programme

Each was found by exercising the product, not by reading it.

1. **The crate-name trap.** `[package] name = "keel"` with `[lib] name =
   "keel_framework"` means the documented `use keel::prelude::*` does not
   compile. Every in-repo consumer already aliased it, so nothing caught it.
2. **`.configuration(dir)` does not load a directory.** Documented as "file or
   directory"; `PlatformConfig::load` calls `read_to_string` and returns
   `Access is denied (os error 5)`.
3. **`#[keel_framework::tokio::main]` does not compile.** The expansion names
   `tokio::` unqualified; a `use` binding is required.
4. **`PreparedKeelApplication` lacks `Debug`**, so `expect()`/`expect_err()` on
   the documented `prepare()` return type fail `E0277`.
5. **Generators emitted symbols that do not exist** — `ModuleLifecycle`,
   `AuthorizationEvaluator`, `kelson_postgres`, `kernel::`, `kelson_framework::`.
6. **`tooling/keel-templates/` imported `use kelson::`**, a package that exists
   nowhere, and shipped no `[workspace]`.
7. **`release:inspect` attested to verification it never performed.**
8. **`new` escaped its own target directory** (`../EVIL` wrote outside it).
9. **69/69 gates `PASSED`, 21 on evidence that did not exist.**
10. **A test harness assertion that could never pass** — `--quiet` suppresses the
    very string it asserted.

## 7. Defects found in this programme's own work

Recorded because RFC §64 forbids claiming success this repository has not earned,
and that rule applies to the team implementing it.

- `test_receipts.py` first read **`PASS` with 0 tests passed** — it parsed the
  last `test result:` line, which for a crate with no doc examples is the
  doc-test summary. Fixed: sum all lines, and a zero-test run is `EMPTY`, not
  `PASS`.
- The same script's 6 GiB floor turned a **passing** lane into `NOT_RUN` because
  it never distinguished a cold build from a warm one. Fixed with a warm floor.
- `capability_inventory.py` silently dropped from 76 to 26 capabilities when the
  CLI's dispatcher changed shape — a discovery function returning nothing looked
  like a smaller inventory, not a broken reader. Fixed to read both dispatchers
  and the catalogue.
- `cli_audit.json` shipped a **hand-written summary that disagreed with its own
  enumeration** (15/28 vs 16/27). Fixed to compute it.
- Twelve DX-0 documents were written with **`doc_id` values outside the
  registry's pattern**, and two with `implementation_status: DRAFT`, which is not
  a permitted value. Fixed.
- My own `lib.rs` seam edit left a **shadowing duplicate** of the old profile
  match, so `--profile minimal` still failed after I "fixed" it. Caught by
  executing the binary rather than the tests.

## 8. Environment limits, stated once

Windows `x86_64-pc-windows-msvc`, rustc 1.92.0, offline. No Linux host (`wsl
--list` empty), no Docker, no PostgreSQL/MySQL/Redis/MinIO, no `signtool`, no
`openssl`. Disk began at ~4 GB, fell to **0.07 GB**, recovered to ~9 GB after
removing **1,843 orphaned rustc scratch directories** (2,966 MB) in system temp —
the same trap that made an earlier audit report 91 "test failures" that were
really `StorageFull`.

## 9. Verdict

| Question | Answer |
|---|---|
| Is DX-0 (evidence and baseline) complete? | **Yes**, reproducibly. |
| Is DX-1 (public contract) complete? | **Partly.** The five governance documents exist; the facade gates (`surface`, `semver`) were not run. |
| Is DX-2 (CLI and generator) complete? | **Yes for Windows.** Generates, builds, runs, tests. No installer. |
| Is DX-3 (vertical slice) complete? | **No.** Needs a database and identity wiring. |
| Is DX-4 (testkit, consumer) complete? | **Yes** — `L-CONSUMER` green from outside the workspace. |
| Is DX-5 (release engineering) complete? | **No.** No artifact, no signature, no SBOM. |
| Is DX-6 (production beta) reached? | **No.** Four `BLOCKED` capabilities. |
| Is DX-7 (stable ecosystem) reached? | **No.** Nothing is published. |
| Can an independent developer build and run an application today, on Windows, from this tree? | **Yes** — the first time that has been true. |

**The governing rule, held:** KELSON is not production-ready because its internals
are sophisticated. It becomes production-ready when external applications can
depend on its public contracts and survive real operating conditions. One
external application can now depend on the public contract, and a machine has
watched it survive a build, a boot, an HTTP request and a shutdown. It has not
yet survived a database, a Linux host, or an upgrade.

## Reproducing every claim

```bash
python tools/dx001/gate_evidence.py
python tools/dx001/capability_inventory.py --write
python tools/dx001/check_consumer.py
python tools/dx001/test_receipts.py --show
cargo test -p keel --offline --target-dir target/k
cargo test -p kelson-cli --offline --target-dir target/k
cargo test --offline --manifest-path qualification/external-consumer/Cargo.toml \
  --target-dir target/qualification-consumer
cargo run -p xtask -- dep-rules
python tools/docs/validate_metadata.py
```
