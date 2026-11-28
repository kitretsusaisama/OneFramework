# RF01 — Source Audit and Repository Intelligence

## Scope and provenance

The uploaded handbook ZIP contains an extractable source tree `kelson_kf23_work/`. The audit was run against that extracted tree. The archive has no `.git` metadata, and the execution environment has no `cargo` or `rustc` binary.

## Current source facts

| Measure | Current observation |
|---|---:|
| Cargo workspace members | 79 |
| Parsed package manifests | 100 (79 workspace members plus non-member/fixture/template manifests) |
| Cargo manifests on disk | 102 |
| Rust source files | 1,208 |
| Rust `#[test]` / `#[tokio::test]` attributes, approximate grep count | 3,965 |
| Direct dependency edges scanned by KF01 | 723 |
| Internal edges | 340 |
| External edges | 383 |
| Explicit workspace exclusions | 20 |
| KF00 blockers | 0 |
| KF00 warnings | 3 |
| KF01 blockers | 22 |
| KF01 warnings | 181 |
| KF02 source checks | 49 (43 pass, 0 blockers, 6 warnings) |

The grep-based Rust test count is approximate: it counts test attributes in source files, not unique compiled tests and not successful execution.

## KF00 current result

`python scripts/kf00_repo_audit.py` returned PASS with zero structural blockers. Warnings:

- No Git metadata: source cannot be tied to a commit.
- Cargo unavailable: compilation/tests not run.
- rustc unavailable: compiler validation not run.

The older KF00 report in the archive says `crates/build` is missing. That finding is stale for this extracted snapshot: `crates/build/Cargo.toml` and `src/{lib,graph,planner,trace}.rs` are present, and the current KF00 auditor passes.

## KF01 initial blockers at RF01 intake

All 22 current blockers are exact dependency allowlist drift, not missing source packages:

### Internal edges (5)

- `adapters -> keel-runtime-control`
- `adapters -> keel-scheduling`
- `keel-runtime-control -> keel-contracts`
- `keel-runtime-control -> keel-integrity`
- `release -> keel-integrity`

### External edges (17)

- `build -> semver`
- `keel-contracts -> sha2`
- `keel-engine -> sha2`
- `keel-runtime-control -> base64`
- `keel-runtime-control -> bytes`
- `keel-runtime-control -> http-body-util`
- `keel-runtime-control -> hyper`
- `keel-runtime-control -> hyper-util`
- `keel-runtime-control -> reqwest`
- `keel-runtime-control -> rustls`
- `keel-runtime-control -> sha2`
- `keel-runtime-control -> tokio`
- `keel-runtime-control -> tokio-rustls`
- `keel-runtime-control -> uuid`
- `keel-runtime-control -> zeroize`
- `release -> ring`
- `xtask -> sha2`

These are not auto-approved in P0. Each must be reviewed against the package's actual use, class matrix, optional-feature behavior and intended dependency direction. The exact dependency policy remains unchanged pending that review.


## KF01 current result after RF07

RF07 reviewed the 22 intake findings individually against source use and the topology class matrix. Twenty direct edges were retained and added to the exact dependency allowlist with source-backed rationales; the unused `release -> ring` dependency was removed. The class-invalid `adapters -> keel-runtime-control` edge was eliminated by moving persistence-facing DTOs and ports to `keel-contracts`. The latest pre-Cargo audit reports **0 blockers and 181 governance warnings**. The evidence is recorded in `../RF07/README.md` and `../RF07/KF01-DEPENDENCY-EDGE-REVIEW.csv`.

## KF01 current warnings

- 79 package owners are unassigned.
- 79 package canonicality decisions are unassessed.
- 16 transitional dependency exceptions are pending approval.
- 7 historical findings still require explicit current-source disposition.

The 79 package rows and their proposed domains are not approved ownership. The policy correctly refuses to count them as ownership coverage.

## Important source correction

The old KF01 report says `crates/build` and its path dependency are absent. In the extracted source they exist. The current static audit sees 79 workspace member manifests and no KF00 blocker. Keep both facts: the old report documents a previous source state; the current audit describes this archive.

The archive contains no `AGENTS.md` and no standalone ADR-0052 decision record, although root manifest/tooling comments cite both as authorities. Root `Cargo.toml` comments were corrected to remove its direct `AGENTS.md` references and to describe the nine umbrellas as intended integration groupings rather than approved package dispositions. The historical ADR-0052 references elsewhere are preserved as traceability gaps; this programme does not invent a missing historical ADR.

## Audit limitations

- No `cargo metadata --locked` output was produced.
- No Rust build, rustfmt, Clippy or Rust test execution was possible.
- No Git commit identity is available.
- Static dependency parsing does not prove target-specific/feature-resolved compilation.
- Source similarity does not prove behavioral duplication.
- Test attribute count does not prove test execution.

## RF01 acceptance

RF01 static inventory is complete for the archive snapshot. RF01 is not fully closed until the same audit is repeated in the canonical Git checkout with the pinned Rust toolchain and all KF01 findings have current dispositions.
