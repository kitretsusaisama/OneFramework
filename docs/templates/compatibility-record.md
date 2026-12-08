---
doc_id: KELSON-TPL-029
title: Compatibility Record Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - engineering
  - architecture
  - operations
  - external-developer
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

# Compatibility Record Template

A compatibility record states which versions of which things work together, for
how long, and what breaks when they do not. It is the document a support engineer
consults before telling a customer whether their combination is supported, so
every row is either verified or marked as unverified.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Scope

| Field | Value |
|---|---|
| Component | {{PLACEHOLDER}} |
| Compatibility dimensions | {{PLACEHOLDER}} |
| Record owner | {{PLACEHOLDER}} |
| Verified at commit | {{PLACEHOLDER}} |
| Next review | {{PLACEHOLDER}} |

## 2. Compatibility policy

| Change | Classification | Notice | Support window |
|---|---|---|---|
| Patch release | compatible | none | {{PLACEHOLDER}} |
| Minor release | compatible | release notes | {{PLACEHOLDER}} |
| Major release | breaking | migration guide | {{PLACEHOLDER}} |
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

State whether compatibility is promised for the wire format, the source surface,
the configuration schema, the database schema, or some subset. "Compatible" with
no dimension named is not a promise.

## 3. Support matrix

| Component version | Toolchain | Operating system | Database | Status | Verified |
|---|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | supported / deprecated / unsupported | `{{evidence_term}}` |

Mark unverified combinations `NOT_RUN`. A support matrix built from assumption
becomes a support incident.

## 4. Interoperability

| Producer version | Consumer version | Works | Notes |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no / untested | {{PLACEHOLDER}} |

Two-directional interoperability is two rows. A new client against an old server
is a different fact from an old client against a new server.

## 5. Wire and data format

| Format | Version field | Backwards compatible | Forwards compatible | Frozen at |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no | yes / no | {{PLACEHOLDER}} |

State the reader's obligation when it meets an unknown field or an unknown
version. "Ignore unknown fields" and "reject unknown versions" are policies that
must be written down.

## 6. Surface compatibility

| Surface | Kind | Stability tier | Compared by | Last comparison |
|---|---|---|---|---|
| `API-NNNN` | library / HTTP / CLI / events | `{{tier}}` | `cargo xtask surface` | {{PLACEHOLDER}} |

## 7. Deprecation and removal schedule

| Item | Deprecated in | Removal in | Replacement | Consumers notified |
|---|---|---|---|---|
| {{PLACEHOLDER}} | `REL-NNNN` | `REL-NNNN` | {{PLACEHOLDER}} | yes / no |

## 8. Upgrade path

| From | To | Steps required | Breaking | Reversible |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no | yes / no |

The procedure itself belongs in the [migration guide](migration-guide.md); this
record states which version pairs have a supported path at all.

## 9. Rollback

| Version pair | Rollback possible | Procedure | Data impact |
|---|---|---|---|
| {{PLACEHOLDER}} | yes / no | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

A supported upgrade with no rollback path is a one-way door and must be labelled
as one here, before a consumer discovers it during a change window.

## 10. Known incompatibilities

| Combination | Symptom | Cause | Resolution |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 11. Verification

| Claim | Method | Evidence | Term | Commit |
|---|---|---|---|---|
| Matrix rows marked supported were exercised | {{PLACEHOLDER}} | `{{path}}` | `{{evidence_term}}` | {{PLACEHOLDER}} |
| Unsupported combinations fail predictably | {{PLACEHOLDER}} | `{{path}}` | `{{evidence_term}}` | {{PLACEHOLDER}} |

Terms follow [the evidence vocabulary](../governance/evidence-vocabulary.md) and
are valid only for the commit recorded beside them.

## 12. Limitations

| Limitation | Affects which rows | Consequence |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
