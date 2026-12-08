---
doc_id: KELSON-TPL-024
title: Release Notes Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - engineering
  - external-developer
  - operations
  - product
classification: internal
created: 2026-12-08
updated: 2026-12-08
source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d
related_adrs: []
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence: []
related_releases: []
review_cycle: on-change
---

# Release Notes Template

Release notes tell a consumer what changed in this release, what will break for
them, and what they must do about it. They are written for the person upgrading,
not for the person who wrote the change: every breaking change names its migration
path and every deprecation names its removal release.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Release identity

| Field | Value |
|---|---|
| Release | `REL-NNNN` |
| Version | {{PLACEHOLDER}} |
| Release date | {{PLACEHOLDER}} |
| Commit | {{PLACEHOLDER}} |
| Previous release | `REL-NNNN` |
| Release owner | {{PLACEHOLDER}} |
| Support status | {{PLACEHOLDER}} |

## 2. Summary

Three sentences describing the theme of the release and who should care.

{{PLACEHOLDER}}

## 3. Highlights

| Highlight | Audience | Why it matters |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 4. Changes

### Added

| Item | Package or area | Identifier | Stability |
|---|---|---|---|
| {{PLACEHOLDER}} | `{{package}}` | `API-NNNN` / `REQ-NNNN` | `{{tier}}` |

### Changed

| Item | Package or area | Previous behaviour | New behaviour |
|---|---|---|---|
| {{PLACEHOLDER}} | `{{package}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Fixed

| Item | Package or area | Symptom fixed | Reference |
|---|---|---|---|
| {{PLACEHOLDER}} | `{{package}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Removed

| Item | Package or area | Removal reason | Migration guide |
|---|---|---|---|
| {{PLACEHOLDER}} | `{{package}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Security

| Item | Severity | Advisory | Affected versions |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

If a security fix is embargoed, say that a fix exists and where the advisory will
be published. Do not describe the vulnerability before the advisory exists.

## 5. Breaking changes

| Change | Affected consumers | Detection | Required action |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | compile error / runtime failure / silent behaviour change | {{PLACEHOLDER}} |

A silent behavioural break is the only unacceptable one. If it cannot be detected,
treat the release as a major version.

## 6. Deprecations

| Item | Deprecated in | Replacement | Removal in | Reason |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `REL-NNNN` | {{PLACEHOLDER}} |

## 7. Upgrade path

| From version | To version | Steps | Estimated effort | Reversible |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |

The migration procedure itself lives in the
[migration guide](migration-guide.md); this table routes to it.

## 8. Known issues

| Issue | Impact | Workaround | Fixed in |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `REL-NNNN` |

## 9. Verification of this release

| Claim | Evidence | Term | Commit |
|---|---|---|---|
| Artefacts build reproducibly | `{{path}}` | `{{evidence_term}}` | {{PLACEHOLDER}} |
| Tests pass | `{{path}}` | `{{evidence_term}}` | {{PLACEHOLDER}} |
| Signatures verify | `{{path}}` | `{{evidence_term}}` | {{PLACEHOLDER}} |
| {{PLACEHOLDER}} | `{{path}}` | `{{evidence_term}}` | {{PLACEHOLDER}} |

Release notes that claim a verified release must point at the verification, and
the evidence term is valid only for the recorded commit.

## 10. Support matrix

| Component | Minimum supported | Tested with | Notes |
|---|---|---|---|
| Toolchain | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Operating system | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Database | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 11. Rollback

| Aspect | Value |
|---|---|
| Rollback target | `REL-NNNN` |
| Steps | {{PLACEHOLDER}} |
| Data compatibility | {{PLACEHOLDER}} |
| Decision owner | {{PLACEHOLDER}} |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
