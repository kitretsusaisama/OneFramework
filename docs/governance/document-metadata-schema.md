---
doc_id: KELSON-GOV-003
title: Document Metadata Schema
document_type: governance
domain: governance

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture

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
  - docs/registry/schema/document-metadata.schema.json
related_releases: []

review_cycle: on-change
---

# Document Metadata Schema

Every governed document in `docs/` carries a YAML frontmatter block. This page
is the normative definition; `docs/registry/schema/document-metadata.schema.json`
is the machine-readable form and the file `validate_metadata.py` enforces.

## 1. Permitted YAML subset

The parser in `tools/docs/doclib.py` implements a **strict subset** of YAML. A
document using anything outside it is reported as a violation, not silently
misread:

| Construct | Permitted form |
|---|---|
| Scalar | `key: value` |
| Quoted scalar | `key: "value"` or `key: 'value'` |
| Block list | `key:` then `  - item` lines |
| Empty list | `key: []` |
| Comment | `# …` on its own line |

**Not permitted:** nested mappings, inline flow lists with items (`[a, b]`),
multi-line block scalars (`|`, `>`), anchors, aliases, or tags. If a field
genuinely needs a nested structure, it belongs in a registry JSON file, not in
frontmatter.

## 2. Required fields

| Field | Type | Rule |
|---|---|---|
| `doc_id` | string | Unique across the tree. Must match `^[A-Z][A-Z0-9]*(-[A-Z0-9]+)*-\d{3}$`. Never reused — see [KELSON-GOV-004](document-id-registry.md). |
| `title` | string | Must equal the document's first `<h1>`. |
| `document_type` | enum | One of the 34 values in §3. |
| `domain` | string | Must match the document's directory domain (see §4). |
| `status` | enum | `DRAFT`, `IN_REVIEW`, `APPROVED`, `PUBLISHED`, `SUPERSEDED`, `ARCHIVED`. |
| `version` | string | Semver `MAJOR.MINOR.PATCH`. |
| `owner` | string | Role or person. `UNASSIGNED` is legal and honest; a fabricated name is not. |
| `audience` | list | At least one value from §5. |
| `classification` | enum | `public`, `internal`, `confidential`, `restricted`. |
| `created` | date | `YYYY-MM-DD`. |
| `updated` | date | `YYYY-MM-DD`. Must be ≥ `created`. |
| `review_cycle` | enum | `on-change`, `quarterly`, `annual`. |

## 3. `document_type` values

```
charter          executive        requirement      architecture
adr              rfc              hld              lld
specification    subsystem        kernel-layer     api-spec
database         security         test-plan        test-report
qualification-report              implementation-report
audit-report     benchmark-report deployment       runbook
incident         postmortem       release-notes    migration
package-readme   tutorial         troubleshooting  compatibility
assurance-report governance       index            template
```

`template` is only for files under `docs/templates/`. A template's body may
contain `{{PLACEHOLDER}}`; every other document may not (§6).

## 4. `domain` values and their directories

| `domain` | Canonical directory |
|---|---|
| `project` | `docs/00-project/` |
| `architecture` | `docs/architecture/` |
| `kernel` | `docs/kernel/` |
| `specification` | `docs/specifications/` |
| `subsystem` | `docs/subsystems/` |
| `developer-experience` | `docs/developer-guide/` |
| `api` | `docs/api/` |
| `database` | `docs/database/` |
| `security` | `docs/security/` |
| `quality` | `docs/quality/` |
| `build-release` | `docs/build-release/` |
| `operations` | `docs/operations/` |
| `compatibility` | `docs/compatibility/` |
| `governance` | `docs/governance/` |

A document physically outside its domain's directory is a violation. This is
what stops a new `docs/security/` page from quietly landing in `docs/` root.

## 5. `audience` values

`engineering`, `architecture`, `security`, `operations`, `quality`, `product`,
`executive`, `external-developer`, `auditor`.

## 6. Unresolved markers

The following must not appear in the frontmatter or body of any document whose
`status` is `APPROVED` or `PUBLISHED`:

```
TBD   TODO   FIXME   XXX   {{   }}
```

Exception: documents under `docs/templates/` and `docs/documentation-audit/`
(derived output) are exempt. A published document that still says `TBD` is a
document nobody finished.

## 7. Optional fields

| Field | Type | Purpose |
|---|---|---|
| `reviewers` | list | Requested reviewers |
| `source_commit` | string | Commit the content was verified against |
| `related_adrs` | list | `ADR-NNNN` identifiers |
| `related_specs` | list | `SPEC-NNNN` |
| `related_packages` | list | Real workspace package names only |
| `related_requirements` | list | `REQ-NNNN` / `BR-NNNN` |
| `related_tests` | list | Test function names |
| `related_evidence` | list | Repo-relative evidence paths |
| `related_releases` | list | `REL-NNNN` |
| `supersedes` | list | `doc_id` values this document replaces |
| `superseded_by` | string | `doc_id` of the replacement |
| `implementation_status` | enum | See [KELSON-GOV-006](engineering-maturity.md) |

## 8. Worked example

```yaml
---
doc_id: KELSON-SEC-004
title: Tenant Isolation Threat Model
document_type: security
domain: security

status: DRAFT
version: 0.3.0

owner: UNASSIGNED
reviewers:
  - security
  - architecture

audience:
  - security
  - architecture

classification: confidential

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs:
  - ADR-0039
related_specs: []
related_packages:
  - keel-tenancy
  - keel-scopes
related_requirements:
  - SEC-0003
related_tests:
  - a_read_model_call_without_a_tenant_scope_refuses
related_evidence:
  - conformance/evidence/persistence.json
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---
```

Note `owner: UNASSIGNED`. That is deliberate: the document exists, the
accountability does not. `missing-owner-register.csv` lists every such document
so the gap is visible rather than implied by a plausible-looking name.

## 9. Consequences of a violation

`validate_metadata.py` exits non-zero and prints `path:line: message`. A
document with invalid metadata is not treated as having no metadata — it is
refused. That distinction matters: silently treating a broken header as an
absent one hides the defect.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Initial schema at commit `7bf91e3` |
