---
doc_id: KELSON-TPL-025
title: Migration Guide Template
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

# Migration Guide Template

A migration guide takes a consumer from one version, schema or platform to
another: the mechanical steps, the decisions they must make, the behaviour that
changes, and how to reverse it. It is written against the two real endpoints, not
against an idealized upgrade.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Migration identity

| Field | Value |
|---|---|
| Migration | {{PLACEHOLDER}} |
| From | {{PLACEHOLDER}} |
| To | {{PLACEHOLDER}} |
| Migration owner | {{PLACEHOLDER}} |
| Source release | `REL-NNNN` |
| Target release | `REL-NNNN` |
| Estimated effort | {{PLACEHOLDER}} |
| Reversible | yes / no |

## 2. Who must migrate

| Consumer class | Must migrate | Deadline | Consequence of not migrating |
|---|---|---|---|
| {{PLACEHOLDER}} | yes / no | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 3. What changes

| Change | Kind | Affects | Automatic or manual |
|---|---|---|---|
| {{PLACEHOLDER}} | breaking / deprecation / addition / behaviour | {{PLACEHOLDER}} | automatic / manual |

## 4. Breaking changes in detail

### {{change title}}

| Aspect | Before | After |
|---|---|---|
| Surface | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Behaviour | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Error cases | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

**Detection:** {{PLACEHOLDER}} — compile-time, test failure, or silent change.

**Required action:**

```text
{{before}}
```

becomes

```text
{{after}}
```

Repeat per breaking change. A guide that says only "adjust your code" has not
documented the change.

## 5. Upgrade path

### Step 1 — Prepare

| Action | Check | Rollback |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Step 2 — Migrate

| Action | Command | Expected |
|---|---|---|
| {{PLACEHOLDER}} | `{{command}}` | {{PLACEHOLDER}} |

### Step 3 — Verify

| Check | Expected | Meaning if different |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Step 4 — Clean up

| Action | Reason |
|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} |

For a database migration, state explicitly whether steps are expand-then-contract
and whether the old and new versions must run concurrently during the change.

## 6. Rollback

| Trigger | Steps | Time | Data impact | Irreversible after |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

State what cannot be rolled back. A migration that silently destroys data during
a rollback is the classic incident in this class.

## 7. Automated assistance

| Tool | Purpose | What it does not do |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 8. Compatibility window

| Version pair | Supported during | Notes |
|---|---|---|
| old client / new server | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| new client / old server | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 9. Support matrix after migration

| Component | Supported before | Supported after | Removed at |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `REL-NNNN` |

## 10. Known pitfalls

| Pitfall | Symptom | Avoidance |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 11. Verification of this guide

| Claim | How it was checked | Term | Commit |
|---|---|---|---|
| The path was executed end to end | {{PLACEHOLDER}} | `{{evidence_term}}` | {{PLACEHOLDER}} |
| Rollback was executed | {{PLACEHOLDER}} | `{{evidence_term}}` | {{PLACEHOLDER}} |

A migration guide whose path has never been walked is a proposal. Record the
term honestly, including `NOT_RUN`.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
