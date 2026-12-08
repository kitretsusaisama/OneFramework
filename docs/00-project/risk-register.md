---
doc_id: KELSON-PROJ-004
title: Risk Register
document_type: executive
domain: project

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - executive
  - engineering
  - security
  - auditor

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs: []
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence:
  - docs/documentation-audit/implementation-status-conflicts.csv
  - docs/documentation-audit/documentation-gap-register.csv
related_releases: []

review_cycle: quarterly
---

# Risk Register

Risks to the project, each with the evidence that establishes it and the
acceptance criterion that would close it. **No risk here is accepted** — every
one has `owner: UNASSIGNED`, which is itself the top risk.

## 1. How to read this

Severity reflects consequence if the risk is real and unaddressed, not
likelihood of discovery. Each row names its evidence so a reader can check it
rather than trust it.

## 2. Risks

### R-001 — No accountable owner for any capability

| | |
|---|---|
| **Severity** | High |
| **Evidence** | `docs/architecture/constitution/v2/package-ownership.csv` — 79 rows, all `owner: UNASSIGNED` |
| **Consequence** | Nothing can be ratified, approved, or escalated. Blocks R-002 through R-007. |
| **Closes when** | Every package has a named `accountable_owner` with `owner_approval_state: APPROVED` and a decision reference |

### R-002 — Thirty-three architecture decisions have no document

| | |
|---|---|
| **Severity** | **Blocker** |
| **Evidence** | `docs/documentation-audit/adr-citation-matrix.csv`; `specs/ADR/` absent |
| **Consequence** | Every architectural constraint rests on uncited authority. A future maintainer cannot tell a real decision from a paraphrase in a comment. `ADR-0022` alone is cited by 27 files. |
| **Closes when** | Each cited identifier resolves to a document, or to a new ADR that explicitly supersedes the reference |

### R-003 — The acceptance matrix is not backed by evidence

| | |
|---|---|
| **Severity** | **Critical** |
| **Evidence** | `conformance/acceptance-matrix.csv` — 69/69 `PASSED`, no commit/signer/timestamp; `docs/documentation-audit/evidence-reference-matrix.csv` — 6 named artifacts absent |
| **Consequence** | Any release, audit or customer statement relying on it relied on nothing. |
| **Closes when** | The register is re-run at a named commit with recorded evidence, or withdrawn |

### R-004 — 233 tests fail; 107 only because the disk is full

| | |
|---|---|
| **Severity** | High |
| **Evidence** | `cargo test` at `dfddd20`: 3,166 pass, 233 fail, 19 ignored across 338 targets. 107 failures are `Os { kind: StorageFull }`; the machine has 0 bytes free. |
| **Consequence** | The build passes, so the code type-checks. But ~126 failures remain untriaged, including 6 in `keel-host-worker` where jobs are claimed but handlers never run. Each is either a defect or a wrong assertion, and nobody knows which yet. |
| **Closes when** | Disk is freed, the suite is re-run, and every remaining failure is classified as a defect with a fix or a corrected assertion |

### R-005 — No documentation gate is enforced

| | |
|---|---|
| **Severity** | High |
| **Evidence** | `.github/workflows/` — 6 workflows, none invokes `just`, `tools/ci/*`, rustdoc or any doc validator |
| **Consequence** | Every quality rule in this programme is advisory until wired. Documents drift immediately. |
| **Closes when** | A workflow runs the `tools/docs/*` validators on PRs and blocks on failure |

### R-006 — Two database adapters are unproven equivalent

| | |
|---|---|
| **Severity** | High |
| **Evidence** | Separate migration trees (`database/migrations`, `database/migrations-mysql`); RLS is PostgreSQL-only, MySQL uses tenant schema/principal routing |
| **Consequence** | A tenant-isolation guarantee proven on one engine may not hold on the other. Either could silently permit cross-tenant access. |
| **Closes when** | A conformance suite runs identical isolation tests against both engines with recorded results |

### R-007 — Multi-tenancy is implemented but not qualified

| | |
|---|---|
| **Severity** | High |
| **Evidence** | `README.md` §KF10: `NOT_ACCEPTED`; tenant consumers "not fully migrated"; worker "fails closed" pending bootstrap |
| **Consequence** | The framework's headline enterprise capability is a candidate, not a guarantee. |
| **Closes when** | Tenant consumers are migrated and adversarial cross-tenant tests pass on both engines at a named commit |

### R-008 — Extension trust depends on an unverified module seam

| | |
|---|---|
| **Severity** | Medium |
| **Evidence** | `packages.toml` — six WASM modules; `WasmError::Drift` guard; `ADR-0020` missing |
| **Consequence** | A guest manifest that does not match its sidecar is refused, which is correct. Whether the sandbox limits a *malicious* guest is not established by that guard. |
| **Closes when** | Sandbox escape and resource-exhaustion tests run against a hostile guest module |

### R-009 — Documentation predates its own standard, and nothing migrates it

| | |
|---|---|
| **Severity** | Medium |
| **Evidence** | 0 of 253 baseline documents carry frontmatter; `docs/handbook/`, `docs/engineering/`, `docs/refactor/`, `docs/audits/` are retained as evidence |
| **Consequence** | Only newly authored documents are governed. The bulk remains unclassified and unowned. |
| **Closes when** | Each retained family has an owner and a recorded `SUPERSEDED` or `RETAINED-AS-EVIDENCE` decision |

### R-010 — Three documents claim to be the milestone status authority

| | |
|---|---|
| **Severity** | Medium |
| **Evidence** | `docs/handbook/18-engineering-milestones.md`, `KF23-IMPLEMENTATION-STATUS.md` (53 KB), `docs/refactor/P1/MNC-GRADE-REFRACTOR-STEP-LEDGER.md` |
| **Consequence** | A reader cannot tell which milestone status is current. |
| **Closes when** | One is named authoritative in the source register and the others link to it |

### R-011 — Package documentation coverage is 3 of 79

| | |
|---|---|
| **Severity** | Medium |
| **Evidence** | `docs/documentation-audit/package-documentation-matrix.csv` |
| **Consequence** | An engineer opening a package finds source and no orientation. |
| **Closes when** | Every publishable member carries a README stating purpose, surface and stability |

### R-012 — 44 broken relative links in retained plans

| | |
|---|---|
| **Severity** | Low |
| **Evidence** | `docs/documentation-audit/broken-links.csv` — 21 documents, chiefly `docs/refactor/P1/*` linking one directory too high |
| **Consequence** | Navigation inside the execution plans fails. |
| **Closes when** | Links are corrected in one reviewed change; this programme records them rather than editing evidence |

## 3. Risk summary

| Severity | Count |
|---|---:|
| Blocker | 1 |
| Critical | 1 |
| High | 4 |
| Medium | 5 |
| Low | 1 |

**Aggregate position:** the project's engineering capability is not in question.
Its *verifiability* is. Ten of twelve risks are closed by the same two acts —
assigning owners and running a first qualified build — which is precisely why
R-001 blocks everything else.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Initial register from the Phase Zero audit at commit `7bf91e3` |
