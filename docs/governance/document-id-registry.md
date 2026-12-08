---
doc_id: KELSON-GOV-004
title: Document Identifier Registry
document_type: governance
domain: governance

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering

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
  - docs/registry/documents.json
related_releases: []

review_cycle: on-change
---

# Document Identifier Registry

Every governed document has a `doc_id`. The identifier is permanent: it is how
an ADR, a test, a code comment or a commit message refers to a document without
depending on a path that will move.

## 1. Format

```
KELSON-<DOMAIN>-<NNN>
```

- `KELSON` — fixed prefix. `KEEL` is the crate/facade name; `KELSON` is the
  project. Using one prefix keeps identifiers stable across the ongoing
  `keel`/`kelson` naming migration.
- `<DOMAIN>` — uppercase domain token from the table below.
- `<NNN>` — zero-padded, three digits, allocated monotonically per domain.

Pattern: `^KELSON-[A-Z]+(-[A-Z]+)*-\d{3}$`

Examples: `KELSON-ARCH-001`, `KELSON-SEC-004`, `KELSON-GOV-012`.

## 2. Domain tokens

| Token | Domain | Directory |
|---|---|---|
| `PROJ` | Project and executive | `docs/00-project/` |
| `ARCH` | Architecture | `docs/architecture/` |
| `KRN` | Kernel and foundation | `docs/kernel/` |
| `SPEC` | Technical specification | `docs/specifications/` |
| `SUB` | Subsystem engineering | `docs/subsystems/` |
| `DX` | Developer experience | `docs/developer-guide/` |
| `API` | API reference | `docs/api/` |
| `DB` | Database engineering | `docs/database/` |
| `SEC` | Security and privacy | `docs/security/` |
| `QA` | Quality and verification | `docs/quality/` |
| `BUILD` | Build, release, supply chain | `docs/build-release/` |
| `OPS` | Operations and SRE | `docs/operations/` |
| `COMPAT` | Compatibility and lifecycle | `docs/compatibility/` |
| `GOV` | Engineering governance | `docs/governance/` |
| `TPL` | Template | `docs/templates/` |

## 3. Allocation rules

1. **Allocate at creation, never at review.** A document gets its identifier
   when it is first written, because references to it get written immediately
   after.
2. **Monotonic within a domain.** The next `KELSON-SEC-` document is `-003`
   even if `-002` was archived or rejected. Identifiers are never compacted.
3. **Never reuse.** A retired identifier is retired permanently. Reuse would
   silently retarget every existing reference.
4. **Never renumber.** Moving a document between directories does not change
   its identifier. The `domain` field follows the directory; the token in
   `doc_id` reflects the document's original subject and may legitimately
   differ after a move — record the discrepancy in the document, do not
   renumber.
5. **One document, one identifier.** A document cannot carry two, and two
   documents cannot share one.

## 4. Current allocations

Generated from frontmatter by `tools/docs/doc_audit.py`. Do not maintain this
table by hand — regenerate `docs/registry/documents.json`:

| ID | Document |
|---|---|
| `KELSON-GOV-001` | `docs/governance/README.md` |
| `KELSON-GOV-002` | `docs/governance/documentation-standard.md` |
| `KELSON-GOV-003` | `docs/governance/document-metadata-schema.md` |
| `KELSON-GOV-004` | `docs/governance/document-id-registry.md` |
| `KELSON-GOV-005` | `docs/governance/document-lifecycle.md` |
| `KELSON-GOV-006` | `docs/governance/engineering-maturity.md` |
| `KELSON-GOV-007` | `docs/governance/evidence-vocabulary.md` |
| `KELSON-GOV-008` | `docs/governance/ownership-and-raci.md` |
| `KELSON-GOV-009` | `docs/governance/source-authority-register.md` |
| `KELSON-GOV-010` | `docs/governance/traceability-model.md` |

Documents without a `doc_id` — currently every document outside
`docs/governance/` — are listed in
`docs/documentation-audit/missing-owner-register.csv` and in
`docs/documentation-audit/classification.csv` under `doc_id` blank.

## 5. Relation to other identifiers

`doc_id` is a **document** identifier. It is not any of the following, and a
reference of the wrong type is a traceability defect:

| Prefix | Identifies | Registry |
|---|---|---|
| `ADR-NNNN` | Architecture decision record | `docs/architecture/adr-register.md` |
| `REQ-NNNN` | System requirement | `docs/registry/requirements.json` |
| `BR-NNNN` | Business requirement | `docs/registry/requirements.json` |
| `SEC-NNNN` | Security control | `docs/security/control-catalogue.md` |
| `TEST-NNNN` | Verification test | `docs/registry/tests.json` |
| `EVID-NNNN` | Evidence record | `docs/registry/evidence.json` |
| `REL-NNNN` | Release | `docs/registry/releases.json` |
| `OPS-NNNN` | Operational runbook | `docs/registry/runbooks.json` |
| `API-NNNN` | Public API entry | `platform/keel-contracts/api-registry.toml` |

## 6. Enforcement

`tools/docs/check_duplicate_ids.py` refuses:

- Two documents sharing a `doc_id`.
- A `doc_id` not matching the pattern.
- A `doc_id` whose domain token is not in §2.
- A document under a domain directory with no `doc_id` at all, once that
  domain has been migrated to metadata (see the migration register).

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Initial registry at commit `7bf91e3` |
