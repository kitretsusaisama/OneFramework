---
doc_id: EGHIL-GOV-033
title: "DX-001 10 — Risk Register"
document_type: governance
domain: governance

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - executive
  - engineering
  - architecture
  - security

classification: internal

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196

related_adrs: []
related_specs: []
related_packages: []
related_requirements:
  - RFC-DX-001
related_tests: []
related_evidence:
  - docs/engineering/dx-001/capability-inventory.json
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# DX-001 10 — Risk Register

RFC §50 lists fifteen risks. This register records which are **present** in this
tree, what the measured evidence is, and what would close them. Where a risk is
absent it says so rather than inventing a mitigation for nothing.

Severity is about consequence if the product ships as-is; every item here is
already true today.

## Present risks

| # | Risk | Severity | Measured evidence | What closes it |
|---|---|---|---|---|
| R-1 | **CLI commands report success they did not achieve** | Critical | 28 of 48 commands return constants; `release:inspect` returns `APPROVED` for a file it never opens | Each command either does the work or exits non-zero with `implementation_status: NOT_IMPLEMENTED`. In flight (T2). |
| R-2 | **Generated application is not a EGHIL application** | Critical | Generated `Cargo.toml` has no framework dependency | Scaffold depends on the facade; a generated-app test builds and serves it. In flight (T4). |
| R-3 | **Acceptance register marks unproven work PASSED** | High | 21 of 69 gates cite evidence that does not exist | `tools/dx001/gate_evidence.py`; reclassify to `NOT RUN`. In flight (T3). |
| R-4 | **Public facade does not compile as documented** | High | `E0433 unlinked crate eghil`; `[lib] name = "eghil_framework"` | Document the shipped spelling; an external consumer fixture proves it. In flight (T5). |
| R-5 | **`new` escapes its target directory and overwrites silently** | High | `eghil new ../EVIL` wrote outside the target; re-run destroyed a modified README | Name validation, containment check, `--force`. In flight (T2). |
| R-6 | **No distribution channel exists** | High | `eghil`/`eghil-cli` absent from crates.io; `eghil` is an unrelated 2018 crate | Decide the name; publish. **Blocked on a human naming decision.** |
| R-7 | **Release integrity is unproven** | High | No artifact, no signature, no SBOM, no provenance has ever been produced | Produce one signed artifact end to end. **Blocked: no key material, no signing toolchain.** |
| R-8 | **Linux is unqualified** | High | No Linux host in this environment | A Linux runner running the Windows lane. **Blocked: environment.** |
| R-9 | **Database support is uncertified** | High | No PostgreSQL/MySQL anywhere; `migrate:*` returns constants | A backend certified per-backend. **Blocked: infrastructure.** |
| R-10 | **Tenant isolation is unproven** | High | `conformance/threat-control-test-map.csv`: every tenancy threat `NOT RUN` | Adversarial cross-tenant suite on a live database. **Blocked: infrastructure.** |
| R-11 | **Generated `.env.example` invites a weak key** | Medium | `APP_KEY=change-me-to-a-32-byte-minimum-key` passes a length check | Obvious placeholder + explicit placeholder rejection at boot. |
| R-12 | **`config:show` redaction is a keyword heuristic** | Medium | Keys containing `key`/`token`/`secret` are redacted; a `dsn` or `signer` value is not | Structured secret marking rather than key-name matching. |
| R-13 | **Every supply-chain gate is unexecuted** | Medium | `deny`, `deps-policy`, `deps-duplicates`, secret scan, SBOM: none ran | Run them in CI; record receipts. |
| R-13a | **`deps-policy.toml` per-crate allowlists are not enforced for non-facade members** | Medium | `[allow."eghil-cli"]` was missing `eghil-composition`, `eghil-deployment` and `eghil-integrity` (its own `[dependencies]` names them) and an owned module. `surface` reads only `[allow."eghil"]` (`xtask/src/surface.rs:230`); `dep-rules` reads the entry it has and reports clean against it, so an incomplete entry is silent. | Either enforce per-member allowlists in `dep-rules`, or drop the pretence that the entries are a complete authority. Currently they are documentation of intent with no gate behind them. |
| R-16 | **Documentation promises behaviour the code does not have** | Medium | `.configuration("config")` is documented (in `docs/APP-AUTHORING.md` §1 and the `builder.rs` doc comment) as accepting a directory; `PlatformConfig::load` only calls `read_to_string`, so a directory fails with `ERR_INTERNAL … config read config: Access is denied. (os error 5)`. A file path works. | Either implement directory loading or correct the docs and the doc comment. **Found during DX-001 T4** by an agent who tried the documented call and got an error. |
| R-17 | **A re-exported `tokio` macro does not work through the facade** | Low | `#[eghil_framework::tokio::main]` fails with `E0433: unresolved module or unlinked crate tokio`, because the macro's expansion names `tokio::` unqualified. A `use eghil_framework::tokio;` binding before `#[tokio::main]` works. | The generated template must use the binding **with a comment explaining why**, or a future "simplification" will silently reintroduce the break. |
| R-18 | **Generated modules named symbols that do not exist** | High | The `make:*` generators emitted `eghil_lifecycle::ModuleLifecycle`, `platform_services::authz::AuthorizationEvaluator`, `eghil_postgres`, and `kernel::`/`eghil_framework::`/`eghil_views::` roots — none of which a generated project declares, and two of which exist nowhere in the tree. **Generated modules could not compile.** | **CLOSED under DX-001 T4**: rewritten to `eghil_framework::`-rooted paths over facade types, with the reason in the generated code's own doc comment (ADR 0031 excludes persistence engines from the facade). |
| R-19 | **`tooling/eghil-templates/` imported a nonexistent package** | Medium | Both template trees carried `use eghil::` — a package that exists nowhere — and no `[workspace]` table. | **CLOSED under DX-001 T4**: rewired to `eghil_framework::`, `[workspace]` added, plus guard tests that fail on a recurring `use eghil::`/`use kernel::`/`use eghil_views::` or a workspace-less manifest. |
| R-20 | **A harness assertion that could never pass** | Medium | `tests/generated_app.rs:417` asserted that `tests/smoke.rs` appeared in `cargo test --quiet` output. `--quiet` suppresses the `Running <target>` headers, so the assertion was structurally unsatisfiable and the lane could only ever be red. | **CLOSED**: asserts the file exists on disk instead. Recorded because it is the same species as the 69 `PASSED` gates — an artifact whose relationship to reality was never confirmed — and it cost two agents a diagnosis cycle each. |
| R-14 | **Compatibility gate is untestable in principle** | Medium | `upgrade-fixture` depends on a registry package that has never been published | A first release. |
| R-15 | **Test evidence is one aggregate run from November** | Medium | 3,314 passed / 85 failed recorded; not reproduced | Per-lane receipts green in CI. |

## Risks closed or downgraded during DX-001

Recorded because a register that only ever grows is not a register.

| # | Risk | Was | Now | What closed it |
|---|---|---|---|---|
| R-2 | Generated application is not a EGHIL application | Critical | **CLOSED** | The scaffold now emits exactly one dependency, `eghil_framework = { package = "eghil", path = … }`. A generated app builds offline (`exit 0`), serves `/health` `200`, `/readyz` `{"booted":true}`, and its own suite passes 2/0. Receipt `L-GEN`. |
| R-1 | CLI commands report success they did not achieve | Critical | **CLOSED for the 27 demonstrated; open for the remainder** | Each command now carries an `implementation_status` from `catalog.rs` and exits 3 when it does not implement what it claims. `release:inspect` opens and verifies the file instead of answering `APPROVED` unconditionally. |
| R-3 | Acceptance register marks unproven work PASSED | High | **CLOSED** | 21 gates reclassified to `NOT RUN` with owners; `tools/dx001/gate_evidence.py` now exits 0 and refuses the assertion in future. |
| R-5 | `new` escapes its target directory and overwrites silently | High | **CLOSED** | Name grammar, canonicalised containment, `--force`, foreign-manifest refusal. Verified: `new ../evil` → exit 4, `ERR_PATH_TRAVERSAL`, nothing written. |
| R-4 | Public facade does not compile as documented | High | **Documented, not fixed** | The alias is now the documented spelling everywhere it is generated; the mismatch itself persists deliberately (renaming `[lib]` would break the registry). Two docs still need the correction. |

## Risks that are NOT present

Stated so the register is not padded:

| Risk | Why it does not apply yet |
|---|---|
| Telemetry data leakage | No telemetry exporter is wired into any application surface here |
| Plugin privilege escalation | No plugin can be installed: there is no distribution and no registry |
| Insecure hot reload | `eghil dev` is a static stub; nothing reloads |
| Database tenant escape in production | No production deployment exists |
| Malicious project template | Templates are selected from the tree; there is no template registry to poison |

These become real the moment the corresponding capability ships. They are
`REJECTED` as *current* risks, not dismissed forever.

## The meta-risk

R-16 — **the repository's own registers are the primary risk**. R-3, R-1 and the
`69/69 PASSED` matrix are one failure mode: documentary artifacts that assert
success without a mechanism connecting them to reality. That is why this
programme's first deliverable is a tool that refuses the assertion
(`tools/dx001/`) rather than a document that makes a new one.

## Ownership

Every risk above has an `owner_domain` in
`docs/engineering/dx-001/capability-inventory.json`. None has a named human: the
repository's own governance records `owner: UNASSIGNED` on every engineering
document, and that has not changed. It is reported here rather than papered over.

## Status

`SOURCE_PRESENT`. All severities are assigned from measured evidence in
`00-executive-baseline.md`, `03-cli-capability-matrix.md`, `08-security-gap-analysis.md`
and `09-release-pipeline-audit.md`. No risk here is speculative.
