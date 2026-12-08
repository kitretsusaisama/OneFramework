---
doc_id: KELSON-TPL-027
title: Developer Tutorial Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - engineering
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

# Developer Tutorial Template

A tutorial teaches one skill by making the reader do it: a sequence of steps that
each produce a visible result, building to something that works. It is not a
reference and not an explanation — if the reader is reading rather than running,
the document has become a concept guide and should be split.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Tutorial identity

| Field | Value |
|---|---|
| Tutorial | {{PLACEHOLDER}} |
| Skill taught | {{PLACEHOLDER}} |
| Audience | {{PLACEHOLDER}} |
| Prerequisite knowledge | {{PLACEHOLDER}} |
| Time to complete | {{PLACEHOLDER}} |
| Result at the end | {{PLACEHOLDER}} |

## 2. Purpose and what you will build

Describe the finished artifact in two or three sentences and show its final shape.
A reader who cannot picture the destination cannot tell whether they are on track.

```text
{{final output}}
```

## 3. Before you start

| Requirement | How to check | If missing |
|---|---|---|
| Toolchain {{PLACEHOLDER}} | `{{command}}` | {{PLACEHOLDER}} |
| Package access | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Working directory | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 4. Step 1 — {{action}}

State what the reader does, what happens, and what they should see.

```bash
{{command}}
```

Expected output:

```text
{{expected}}
```

**What just happened:** {{PLACEHOLDER}}

## 5. Step 2 — {{action}}

```bash
{{command}}
```

Expected output:

```text
{{expected}}
```

**What just happened:** {{PLACEHOLDER}}

Repeat for each step. Each step changes exactly one thing, so that a failure has
one candidate cause.

## 6. Step 3 — {{action}}

```rust,ignore
// Illustrative only; replace with a compiled example.
{{example}}
```

Rust fences must be classified: `rust,doc-test` when the documentation test gate
compiles it, `rust,ignore` for a fragment. An unclassified Rust fence is refused
by the gate.

## 7. Verify your work

| Check | Command | Expected |
|---|---|---|
| {{PLACEHOLDER}} | `{{command}}` | {{PLACEHOLDER}} |

## 8. Concepts encountered

Introduce each concept only after the reader has already used it.

| Concept | What it meant in the exercise | Where it is explained |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | `SPEC-NNNN` |

## 9. Common failures and diagnosis

| Failure | Symptom | Cause | Fix |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 10. Next steps

| Next tutorial or reference | Why |
|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 11. Verification of this tutorial

| Claim | How it was checked | Term | Commit |
|---|---|---|---|
| Every step was executed in order | {{PLACEHOLDER}} | `{{evidence_term}}` | {{PLACEHOLDER}} |
| The examples compile | `cargo xtask docs-test` | `{{evidence_term}}` | {{PLACEHOLDER}} |

A tutorial nobody has walked through contains at least one step that does not
work. Record the term honestly, including `NOT_RUN`.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
