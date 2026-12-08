---
doc_id: KELSON-TPL-006
title: Request for Comments Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - architecture
  - engineering
  - security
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

# Request for Comments Template

A request for comments proposes a change and invites structured objection before
it is committed to. It differs from an architecture decision record in direction
and timing: an RFC is written before the decision, to gather the objections that
would otherwise surface after implementation; an ADR is written when the decision
is taken. Use an RFC for changes that cross team or package boundaries.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. RFC header

| Field | Value |
|---|---|
| RFC number | `{{RFC_NUMBER}}` |
| Author | {{PLACEHOLDER}} |
| Comment deadline | {{PLACEHOLDER}} |
| Decision owner | {{PLACEHOLDER}} |
| Target decision date | {{PLACEHOLDER}} |
| Resulting decision record | `ADR-NNNN` |

An RFC with no decision owner and no deadline is a discussion, not a request for
comments, and should be circulated as a design note instead.

## 2. Summary

Three to six sentences. Someone who reads only this section should know what is
being proposed, why it matters and what they are being asked to object to.

{{PLACEHOLDER}}

## 3. Motivation

- **Problem this solves:** {{PLACEHOLDER}}
- **Who is hurt by the status quo:** {{PLACEHOLDER}}
- **What happens if we do nothing:** {{PLACEHOLDER}}
- **Prior attempts:** {{PLACEHOLDER}}

Use cases this proposal must serve:

| Use case | Actor | Today | After this proposal |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 4. Guide-level explanation

Explain the proposal to someone who will use it but not implement it. No type
names, no module paths — the vocabulary of the user's problem only.

{{PLACEHOLDER}}

Include at least one worked example written the way documentation would present
it.

## 5. Reference-level explanation

The precise specification: interfaces, types, invariants, error behaviour and the
rules an implementer must follow.

### Interfaces

| Item | Kind | Signature or shape | Stability tier |
|---|---|---|---|
| {{PLACEHOLDER}} | function / type / trait / command / endpoint | {{PLACEHOLDER}} | experimental / stable |

### Invariants

- {{PLACEHOLDER}}

### Error behaviour

| Condition | Detected by | Result | Recoverable |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |

### Interactions with existing behaviour

| Existing element | Change required | Backwards compatible |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no — see §8 |

## 6. Drawbacks

| Drawback | Severity | Who bears it | Mitigation |
|---|---|---|---|
| {{PLACEHOLDER}} | high / medium / low | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

An RFC with an empty drawbacks section has not been reviewed by anyone hostile to
it yet.

## 7. Rationale and alternatives

| Alternative | Summary | Why not chosen |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Then answer directly: **why is this design the right one now?**

{{PLACEHOLDER}}

## 8. Prior art

| Prior art | Where | What we take from it | What we reject |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Cite repositories, specifications or published designs by name. "Everyone does
it this way" is not prior art.

## 9. Unresolved questions

| Question | Blocks decision | Proposed resolution | Owner |
|---|---|---|---|
| {{PLACEHOLDER}} | yes / no | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 10. Future possibilities

Work this proposal deliberately defers. Recording it here stops it being
rediscovered as a surprise.

- {{PLACEHOLDER}}

## 11. Comment disposition

| Comment | Raised by | Disposition | Rationale |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | accepted / rejected / deferred | {{PLACEHOLDER}} |

A comment that changed the proposal should be visible as a change, not silently
absorbed.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
