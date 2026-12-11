# Phase Zero documentation audit — summary

**Generated:** 2026-12-11T20:37:56Z  
**Source commit:** `4a74433c9746a0344a159f82e7c7e7c7b7c3eb61`  
**Commit date:** 2026-12-12  
**Generator:** `python tools/docs/doc_audit.py`

> This file and every artifact beside it are **derived output**, not
> canonical documentation. Regenerate rather than edit. A number here
> measures what is present in the tree, never whether a claim is true.

## 1. What was measured

| Metric | Value |
|---|---:|
| Documentation files | 1185 |
| With YAML frontmatter | 121 |
| With a declared owner | 2 |
| Duplicated content or identifier | 431 |
| Stale at the audited commit | 0 |
| Links total / broken | 6618 / 300 |
| Workspace packages | 79 |
| Packages with README | 1 |
| Registered public APIs | 63 |
| Required domains absent | 1 |
| Recorded implementation conflicts | 6 |
| Declared evidence artifacts missing | 6 |

## 2. Domain coverage

| Domain | Docs | In canonical dir | State |
|---|---:|---:|---|
| `project` | 8 | 7 | PRESENT_METADATAED |
| `architecture` | 10 | 22 | PRESENT_METADATAED |
| `kernel` | 1 | 1 | PRESENT_METADATAED |
| `specification` | 6 | 1 | PRESENT_METADATAED |
| `subsystem` | 9 | 9 | PRESENT_METADATAED |
| `developer-experience` | 1 | 1 | PRESENT_METADATAED |
| `api` | 1 | 1 | PRESENT_METADATAED |
| `database` | 3 | 2 | PRESENT_METADATAED |
| `security` | 1 | 1 | PRESENT_METADATAED |
| `quality` | 1 | 1 | PRESENT_METADATAED |
| `build-release` | 1 | 1 | PRESENT_METADATAED |
| `operations` | 31 | 17 | PRESENT_METADATAED |
| `compatibility` | 1 | 1 | PRESENT_METADATAED |
| `governance` | 0 | 10 | ABSENT |

## 3. Implementation status conflicts

Every entry below is a claim contradicted by the tree. **None is resolved
here.** The audit records the disagreement; deciding which side is true
requires an authorized human owner.

| ID | Severity | Subject | Claim | Tree shows |
|---|---|---|---|---|
| CONFLICT-001 | CRITICAL | Acceptance matrix status | All 69 rows of conformance/acceptance-matrix.csv are PASSED | No row binds a commit, toolchain, command, timestamp or signer; 7 of the named evidence artifacts do not exist at the declared path |
| CONFLICT-002 | BLOCKER | ADR authority | Architecture decision records ADR-0007..ADR-0053 govern the source tree | specs/ADR/ does not exist and no ADR-NNNN document is present for any of the ADR identifiers cited by source (see adr-citation-matrix.csv for the derived count and the exact citing files) |
| CONFLICT-003 | HIGH | Adopter doc-test corpus | cargo xtask docs-test compiles every declared corpus document | 2 of the 3 declared corpus documents (docs/APP-AUTHORING.md, docs/API-STABILITY.md) do not exist, so the lane refuses with DOCS-TEST-CORPUS-MISSING and its own unit test cannot pass |
| CONFLICT-004 | HIGH | Root governance documents | Governance, security, compatibility and dependency policy are documented at the repository root | GOVERNANCE.md, CONTRIBUTING.md, ARCHITECTURE.md, SECURITY.md, COMPATIBILITY.md, DEPENDENCY-POLICY.md and specs/ADR/README.md are all absent; both gates silently skip the files they cannot find |
| CONFLICT-005 | HIGH | Documentation CI | Documentation checks run in continuous integration | None of the 6 workflows in .github/workflows invokes just, tools/ci/*, rustdoc or any documentation validator |
| CONFLICT-006 | MEDIUM | Package ownership | Every workspace package has an accountable owner | Every row of package-ownership.csv carries owner=UNASSIGNED and owner_approval_state=NOT_APPROVED |

## 4. Evidence references

The acceptance matrix names 18 evidence artifact(s); 6 do not exist at any probed path.

| Evidence ID | Present | Resolved path |
|---|---|---|
| `activation.json` | ABSENT | — |
| `benchmarks/baseline.json` | PRESENT | conformance/evidence/benchmarks/baseline.json |
| `ci-wiring.json` | PRESENT | conformance/evidence/ci-wiring.json |
| `cite-audit.json` | PRESENT | conformance/evidence/cite-audit.json |
| `composition.json` | PRESENT | conformance/evidence/composition.json |
| `dev-loop.json` | PRESENT | conformance/evidence/dev-loop.json |
| `gov-baseline.json` | PRESENT | conformance/evidence/gov-baseline.json |
| `host-fixture.json` | PRESENT | conformance/evidence/host-fixture.json |
| `http.json` | ABSENT | — |
| `observability.json` | ABSENT | — |
| `operations.json` | PRESENT | conformance/evidence/operations.json |
| `persistence.json` | PRESENT | conformance/evidence/persistence.json |
| `plan.json` | ABSENT | — |
| `release-evidence.json` | PRESENT | conformance/evidence/release-evidence.json |
| `rls-tenancy.json` | ABSENT | — |
| `sdk-fixture.json` | PRESENT | conformance/evidence/sdk-fixture.json |
| `unsafe-inventory.toml` | PRESENT | conformance/unsafe-inventory.toml |
| `wasm-ext.json` | ABSENT | — |

## 5. Package documentation coverage

1 of 79 workspace members carry a README.md.

Undocumented members (first 40):

- `crates/adapters` (`adapters`)
- `crates/application` (`application`)
- `crates/build` (`build`)
- `crates/control` (`control`)
- `platform/eghil-adapter-kit` (`eghil-adapter-kit`)
- `platform/eghil-agents` (`eghil-agents`)
- `automation/eghil-analyzer` (`eghil-analyzer`)
- `platform/eghil-application-host` (`eghil-application-host`)
- `conformance/eghil-arch-validation` (`eghil-arch-validation`)
- `platform/eghil-audit` (`eghil-audit`)
- `platform/eghil-buffer` (`eghil-buffer`)
- `platform/eghil-cache` (`eghil-cache`)
- `tooling/eghil-cli` (`eghil-cli`)
- `platform/eghil-client` (`eghil-client`)
- `automation/eghil-codegen` (`eghil-codegen`)
- `platform/eghil-command` (`eghil-command`)
- `platform/eghil-composition` (`eghil-composition`)
- `platform/eghil-configuration` (`eghil-configuration`)
- `tooling/eghil-console` (`eghil-console`)
- `platform/eghil-context` (`eghil-context`)
- `platform/eghil-contract` (`eghil-contract`)
- `platform/eghil-contracts` (`eghil-contracts`)
- `platform/eghil-core` (`eghil-core`)
- `platform/eghil-deployment` (`eghil-deployment`)
- `platform/eghil-elevation` (`eghil-elevation`)
- `platform/eghil-engine` (`eghil-engine`)
- `platform/eghil-entities` (`eghil-entities`)
- `platform/eghil-events` (`eghil-events`)
- `platform/eghil-export` (`eghil-export`)
- `platform/eghil-feature-flags` (`eghil-feature-flags`)
- `examples/eghil-host-demo` (`eghil-host-demo`)
- `examples/eghil-host-worker` (`eghil-host-worker`)
- `platform/eghil-http` (`eghil-http`)
- `platform/eghil-http-client` (`eghil-http-client`)
- `platform/eghil-identity` (`eghil-identity`)
- `platform/eghil-integrity` (`eghil-integrity`)
- `platform/eghil-jobs` (`eghil-jobs`)
- `platform/eghil-lifecycle` (`eghil-lifecycle`)
- `platform/eghil-logging` (`eghil-logging`)
- `platform/eghil-mcp` (`eghil-mcp`)
- … and 38 more in `package-documentation-matrix.csv`

## 6. Broken links

300 broken relative link(s) across 65 document(s).

| Document | Broken links |
|---|---:|
| `docs/refactor/P1/CONTROL-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md` | 1 |
| `docs/refactor/P1/CRATES-APPLICATION-ALL-TO-ALL-MASTER-PLAN.md` | 2 |
| `docs/refactor/P1/DATA-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md` | 1 |
| `docs/refactor/P1/DEEP-COVERAGE-MATRIX.md` | 2 |
| `docs/refactor/P1/DEEP-INDEX.md` | 2 |
| `docs/refactor/P1/DEEP-PLATFORM-DATA.md` | 2 |
| `docs/refactor/P1/DEEP-PLATFORM-RUNTIME.md` | 1 |
| `docs/refactor/P1/DEEP-R1-GOV.md` | 2 |
| `docs/refactor/P1/DEEP-R2-KERNEL.md` | 4 |
| `docs/refactor/P1/DEEP-R3-COMPOSITION.md` | 3 |
| `docs/refactor/P1/DEEP-R4-FACADE.md` | 3 |
| `docs/refactor/P1/DEEP-R5-AUTH.md` | 3 |
| `docs/refactor/P1/DEEP-R6-DURABLE.md` | 3 |
| `docs/refactor/P1/DEEP-R7-NR.md` | 3 |
| `docs/refactor/P1/DEEP-R8-QUAL.md` | 3 |
| `docs/refactor/P1/GOVERNANCE-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md` | 1 |
| `docs/refactor/P1/NO-REBUILD-ALL-TO-ALL-MASTER-PLAN.md` | 2 |
| `docs/refactor/P1/PLATFORM-ALL-TO-ALL-MASTER-PLAN.md` | 3 |
| `docs/refactor/P1/R0/BASELINE-TRUTH-REPORT.md` | 1 |
| `docs/refactor/P1/RUNTIME-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md` | 1 |
| `docs/refactor/P1/TENANCY-ALL-TO-ALL-MASTER-PLAN.md` | 1 |
| `main-file/vendor/aws/aws-crt-php/README.md` | 1 |
| `main-file/vendor/dflydev/dot-access-data/README.md` | 1 |
| `main-file/vendor/google/apiclient/README.md` | 9 |
| `main-file/vendor/guzzlehttp/guzzle/README.md` | 1 |
| `main-file/vendor/hamcrest/hamcrest-php/CONTRIBUTING.md` | 1 |
| `main-file/vendor/hamcrest/hamcrest-php/README.md` | 6 |
| `main-file/vendor/laravel/prompts/README.md` | 1 |
| `main-file/vendor/laravel/sail/README.md` | 2 |
| `main-file/vendor/laravel/sanctum/README.md` | 1 |
| `main-file/vendor/laravel/socialite/README.md` | 1 |
| `main-file/vendor/laravel/tinker/README.md` | 1 |
| `main-file/vendor/league/commonmark/README.md` | 1 |
| `main-file/vendor/maennchen/zipstream-php/.github/PULL_REQUEST_TEMPLATE.md` | 4 |
| `main-file/vendor/microsoft/microsoft-graph/README.md` | 5 |
| `main-file/vendor/microsoft/microsoft-graph/UPGRADING.md` | 6 |
| `main-file/vendor/monolog/monolog/CHANGELOG.md` | 7 |
| `main-file/vendor/monolog/monolog/README.md` | 6 |
| `main-file/vendor/myclabs/deep-copy/README.md` | 4 |
| `main-file/vendor/nikic/php-parser/README.md` | 12 |
| `main-file/vendor/nunomaduro/collision/README.md` | 1 |
| `main-file/vendor/open-telemetry/api/Logs/README.md` | 1 |
| `main-file/vendor/phiki/phiki/README.md` | 1 |
| `main-file/vendor/phpoffice/phpspreadsheet/CHANGELOG.md` | 8 |
| `main-file/vendor/phpoffice/phpspreadsheet/README.md` | 1 |
| `main-file/vendor/pragmarx/google2fa/README.md` | 1 |
| `main-file/vendor/ramsey/collection/README.md` | 2 |
| `main-file/vendor/ramsey/uuid/README.md` | 2 |
| `main-file/vendor/razorpay/razorpay/documents/account.md` | 2 |
| `main-file/vendor/salla/zatca/README.md` | 2 |
| `main-file/vendor/spatie/backtrace/README.md` | 3 |
| `main-file/vendor/spatie/error-solutions/README.md` | 2 |
| `main-file/vendor/spatie/flare-client-php/README.md` | 1 |
| `main-file/vendor/spatie/ignition/README.md` | 3 |
| `main-file/vendor/spatie/image-optimizer/README.md` | 3 |
| `main-file/vendor/spatie/image/README.md` | 1 |
| `main-file/vendor/spatie/laravel-google-calendar/README.md` | 11 |
| `main-file/vendor/spatie/laravel-ignition/README.md` | 3 |
| `main-file/vendor/spatie/laravel-medialibrary/README.md` | 4 |
| `main-file/vendor/spatie/laravel-package-tools/README.md` | 3 |
| `main-file/vendor/spatie/laravel-permission/README.md` | 3 |
| `main-file/vendor/spatie/temporary-directory/README.md` | 3 |
| `main-file/vendor/tightenco/ziggy/README.md` | 2 |
| `main-file/vendor/webklex/laravel-imap/CHANGELOG.md` | 121 |
| `main-file/vendor/webklex/php-imap/CHANGELOG.md` | 2 |

Full detail in `broken-links.csv`. These are recorded, not repaired:
repairing a historical plan's links would alter evidence.

## 7. Gaps

8 gap(s) registered in `documentation-gap-register.csv`.

- **GAP-DOMAIN-governance** (HIGH): Target-architecture domain has no documentation
- **GAP-PACKAGE-README** (MEDIUM): 78 of 79 workspace members carry no README.md
- **GAP-CONFLICT-001** (CRITICAL): No row binds a commit, toolchain, command, timestamp or signer; 7 of the named evidence artifacts do not exist at the declared path
- **GAP-CONFLICT-002** (BLOCKER): specs/ADR/ does not exist and no ADR-NNNN document is present for any of the ADR identifiers cited by source (see adr-citation-matrix.csv for the derived count and the exact citing files)
- **GAP-CONFLICT-003** (HIGH): 2 of the 3 declared corpus documents (docs/APP-AUTHORING.md, docs/API-STABILITY.md) do not exist, so the lane refuses with DOCS-TEST-CORPUS-MISSING and its own unit test cannot pass
- **GAP-CONFLICT-004** (HIGH): GOVERNANCE.md, CONTRIBUTING.md, ARCHITECTURE.md, SECURITY.md, COMPATIBILITY.md, DEPENDENCY-POLICY.md and specs/ADR/README.md are all absent; both gates silently skip the files they cannot find
- **GAP-CONFLICT-005** (HIGH): None of the 6 workflows in .github/workflows invokes just, tools/ci/*, rustdoc or any documentation validator
- **GAP-CONFLICT-006** (MEDIUM): Every row of package-ownership.csv carries owner=UNASSIGNED and owner_approval_state=NOT_APPROVED

## 8. What this audit does not establish

- It does not show that the workspace compiles. No build, test, clippy or
  rustdoc run is part of Phase Zero; every such lane is `NOT_RUN`.
- It does not certify any capability. Presence of a source file, a trait,
  a migration or a test function is `SOURCE_PRESENT`, never `QUALIFIED`.
- It does not ratify any document. Proposed canonicality tiers require a
  human owner's approval, and every owner is currently `UNASSIGNED`.
- It does not resolve any conflict in section 3.

## 9. Reproducing this audit

```bash
python tools/docs/doc_audit.py
```

Output is written to `docs/documentation-audit/`. The only field that
differs between runs on an unchanged tree is `generated_utc`.
