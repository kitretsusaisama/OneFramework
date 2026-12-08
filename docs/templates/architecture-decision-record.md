---
doc_id: KELSON-TPL-005
title: Architecture Decision Record Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - architecture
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
related_evidence: []
related_releases: []
review_cycle: on-change
---

# Architecture Decision Record Template

An architecture decision record captures one decision, the forces acting on it,
the alternatives rejected and why, and what the decision commits the project to.
It is written when the decision is made, never retrospectively: a decision
record reconstructed from code comments documents the code, not the reasoning.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. How to use this template

1. Copy to `docs/architecture/` and allocate the next free `ADR-NNNN` from
   [`adr-register.md`](../architecture/adr-register.md). Identifiers are
   monotonic and never reused.
2. Fill `status` in the record below. The document's frontmatter `status` and the
   ADR status are different axes: the frontmatter tracks the document lifecycle,
   the ADR status tracks the decision lifecycle.
3. Keep it short. An ADR is one page unless the alternatives are genuinely
   intricate.

## 2. Status

| Field | Value |
|---|---|
| Decision ID | `ADR-NNNN` |
| Decision status | proposed / accepted / rejected / deprecated / superseded |
| Decision date | {{PLACEHOLDER}} |
| Deciders | {{PLACEHOLDER}} |
| Consulted | {{PLACEHOLDER}} |
| Supersedes | {{PLACEHOLDER}} |
| Superseded by | {{PLACEHOLDER}} |

A decision is `accepted` only when a named decider accepted it. An ADR with no
named decider is a proposal, however confidently it is written.

## 3. Context

State the forces at play: the requirement, the constraint, the failure that
prompted the decision, and anything that limits the option space. Write it so a
reader who was not in the room can judge the decision's soundness.

- **Requirement or driver:** `REQ-NNNN` / {{PLACEHOLDER}}
- **Constraints:** {{PLACEHOLDER}}
- **What prompted the decision now:** {{PLACEHOLDER}}
- **Evidence available at decision time:** {{PLACEHOLDER}} — name the term from
  [the evidence vocabulary](../governance/evidence-vocabulary.md) and its commit.

## 4. Decision

One paragraph, present tense, active voice: "We will {{PLACEHOLDER}}."

Then, explicitly:

- **What is now true:** {{PLACEHOLDER}}
- **What is now forbidden:** {{PLACEHOLDER}}
- **What remains open:** {{PLACEHOLDER}}

## 5. Alternatives considered and rejected

| Alternative | Why it was attractive | Why rejected | Would it become viable if |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

An ADR with no rejected alternatives is a decision that was not examined. If
there genuinely was only one option, say why the others were excluded on
constraint grounds.

## 6. Consequences

### Positive

- {{PLACEHOLDER}}

### Negative

- {{PLACEHOLDER}}

### Neutral

- {{PLACEHOLDER}}

### Follow-on work this commits us to

| Work | Owner | Recorded as |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 7. Verification

How anyone can later check whether the decision is actually in force.

| Claim | Check | Evidence term | Where it is recorded |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | `{{evidence_term}}` | `{{path}}` |

A decision nobody can verify is indistinguishable from a preference.

## 8. Affected elements

| Element | Kind | Effect |
|---|---|---|
| {{PLACEHOLDER}} | package / module / interface / database object / deployment | {{PLACEHOLDER}} |

## 9. Superseded-by

| Field | Value |
|---|---|
| Superseding decision | `ADR-NNNN` or none |
| Reason for supersession | {{PLACEHOLDER}} |
| Migration required | {{PLACEHOLDER}} |

When a decision is superseded, this record stays exactly as written and the new
record sets `supersedes`. Rewriting history to look prescient is prohibited.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
