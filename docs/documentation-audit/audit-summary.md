# Phase Zero documentation audit — summary

**Generated:** 2026-12-08T09:05:04Z  
**Source commit:** `b6bb80bb5a40c62e514c2cff30b2187dc57d759d`  
**Commit date:** 2026-12-08  
**Generator:** `python tools/docs/doc_audit.py`

> This file and every artifact beside it are **derived output**, not
> canonical documentation. Regenerate rather than edit. A number here
> measures what is present in the tree, never whether a claim is true.

## 1. What was measured

| Metric | Value |
|---|---:|
| Documentation files | 265 |
| With YAML frontmatter | 12 |
| With a declared owner | 0 |
| Duplicated content or identifier | 0 |
| Stale at the audited commit | 0 |
| Links total / broken | 291 / 44 |
| Workspace packages | 79 |
| Packages with README | 1 |
| Registered public APIs | 58 |
| Required domains absent | 10 |
| Recorded implementation conflicts | 6 |
| Declared evidence artifacts missing | 6 |

## 2. Domain coverage

| Domain | Docs | In canonical dir | State |
|---|---:|---:|---|
| `project` | 1 | 0 | PRESENT_UNMETADATAED |
| `architecture` | 6 | 18 | PRESENT_METADATAED |
| `kernel` | 0 | 0 | ABSENT |
| `specification` | 0 | 0 | ABSENT |
| `subsystem` | 0 | 0 | ABSENT |
| `developer-experience` | 0 | 0 | ABSENT |
| `api` | 0 | 0 | ABSENT |
| `database` | 1 | 0 | PRESENT_UNMETADATAED |
| `security` | 0 | 0 | ABSENT |
| `quality` | 0 | 0 | ABSENT |
| `build-release` | 0 | 0 | ABSENT |
| `operations` | 30 | 16 | PRESENT_UNMETADATAED |
| `compatibility` | 0 | 0 | ABSENT |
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
- `platform/keel-adapter-kit` (`keel-adapter-kit`)
- `platform/keel-agents` (`keel-agents`)
- `automation/keel-analyzer` (`keel-analyzer`)
- `platform/keel-application-host` (`keel-application-host`)
- `conformance/keel-arch-validation` (`keel-arch-validation`)
- `platform/keel-audit` (`keel-audit`)
- `platform/keel-buffer` (`keel-buffer`)
- `platform/keel-cache` (`keel-cache`)
- `platform/keel-client` (`keel-client`)
- `automation/keel-codegen` (`keel-codegen`)
- `platform/keel-command` (`keel-command`)
- `platform/keel-composition` (`keel-composition`)
- `platform/keel-configuration` (`keel-configuration`)
- `tooling/keel-console` (`keel-console`)
- `platform/keel-context` (`keel-context`)
- `platform/keel-contract` (`keel-contract`)
- `platform/keel-contracts` (`keel-contracts`)
- `platform/keel-core` (`keel-core`)
- `platform/keel-deployment` (`keel-deployment`)
- `platform/keel-elevation` (`keel-elevation`)
- `platform/keel-engine` (`keel-engine`)
- `platform/keel-entities` (`keel-entities`)
- `platform/keel-events` (`keel-events`)
- `platform/keel-export` (`keel-export`)
- `platform/keel-feature-flags` (`keel-feature-flags`)
- `examples/keel-host-demo` (`keel-host-demo`)
- `examples/keel-host-worker` (`keel-host-worker`)
- `platform/keel-http` (`keel-http`)
- `platform/keel-http-client` (`keel-http-client`)
- `platform/keel-identity` (`keel-identity`)
- `platform/keel-integrity` (`keel-integrity`)
- `platform/keel-jobs` (`keel-jobs`)
- `platform/keel-lifecycle` (`keel-lifecycle`)
- `platform/keel-logging` (`keel-logging`)
- `platform/keel-mcp` (`keel-mcp`)
- `platform/keel-metrics` (`keel-metrics`)
- … and 38 more in `package-documentation-matrix.csv`

## 6. Broken links

44 broken relative link(s) across 21 document(s).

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

Full detail in `broken-links.csv`. These are recorded, not repaired:
repairing a historical plan's links would alter evidence.

## 7. Gaps

17 gap(s) registered in `documentation-gap-register.csv`.

- **GAP-DOMAIN-kernel** (HIGH): Target-architecture domain has no documentation
- **GAP-DOMAIN-specification** (HIGH): Target-architecture domain has no documentation
- **GAP-DOMAIN-subsystem** (HIGH): Target-architecture domain has no documentation
- **GAP-DOMAIN-developer-experience** (HIGH): Target-architecture domain has no documentation
- **GAP-DOMAIN-api** (HIGH): Target-architecture domain has no documentation
- **GAP-DOMAIN-security** (HIGH): Target-architecture domain has no documentation
- **GAP-DOMAIN-quality** (HIGH): Target-architecture domain has no documentation
- **GAP-DOMAIN-build-release** (HIGH): Target-architecture domain has no documentation
- **GAP-DOMAIN-compatibility** (HIGH): Target-architecture domain has no documentation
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
