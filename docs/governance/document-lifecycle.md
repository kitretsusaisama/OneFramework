---
doc_id: KELSON-GOV-005
title: Document Lifecycle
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
related_evidence: []
related_releases: []

review_cycle: on-change
---

# Document Lifecycle

Six states, the transitions between them, and who may perform each one.

## 1. States

| State | Means | May be cited as authority? |
|---|---|---|
| `DRAFT` | Being written. Content may be wrong or incomplete. | No |
| `IN_REVIEW` | Complete enough for review; awaiting a named reviewer | No |
| `APPROVED` | A named owner accepted accountability for the content | Yes, for its stated scope |
| `PUBLISHED` | Approved and released as part of the documentation set | Yes |
| `SUPERSEDED` | Replaced by a newer document; retained for traceability | No — follow `superseded_by` |
| `ARCHIVED` | Historical. Not maintained. Retained as evidence. | No |

## 2. Transitions

```mermaid
stateDiagram-v2
    [*] --> DRAFT
    DRAFT --> IN_REVIEW: author completes
    IN_REVIEW --> DRAFT: changes requested
    IN_REVIEW --> APPROVED: owner signs
    APPROVED --> PUBLISHED: released
    PUBLISHED --> SUPERSEDED: replacement published
    SUPERSEDED --> ARCHIVED: retention period ends
    PUBLISHED --> ARCHIVED: withdrawn
    ARCHIVED --> [*]
```

| Transition | Requires |
|---|---|
| `DRAFT → IN_REVIEW` | Metadata valid; no unresolved markers; `reviewers` populated |
| `IN_REVIEW → APPROVED` | A named reviewer recorded in `reviewers`; the `owner` field no longer `UNASSIGNED` |
| `APPROVED → PUBLISHED` | Included in a release or an explicit publication decision |
| `PUBLISHED → SUPERSEDED` | A replacement exists and sets `supersedes: [<old doc_id>]` |
| `→ ARCHIVED` | A recorded reason |

**Backwards transitions are legal.** `PUBLISHED → DRAFT` is permitted when a
published document is found to be wrong. That is a correction, not a failure;
what is not permitted is silently editing a published document's substance.

## 3. Who may do what

| Action | Who |
|---|---|
| Create `DRAFT` | Anyone |
| Submit for review | The author |
| Approve | The named `owner`, or a delegate recorded in the approval |
| Publish | The release owner |
| Supersede | Whoever publishes the replacement, with the superseded document's owner notified |
| Archive | The document's owner, with a recorded reason |

**Nobody may approve their own document.** Where no second person exists, the
document stays `IN_REVIEW` — an honest bottleneck rather than a fabricated
sign-off.

## 4. The current state of the tree

At `7bf91e3` there is exactly one lifecycle state observable in the repository:
**none**. No document carries `status` in frontmatter, because no document
carried frontmatter at all.

Every document in `docs/` is therefore, by this governance, `DRAFT` — regardless
of how authoritative it reads. `docs/handbook/` reads as complete; it says so
itself ("28 November 2026"). It has no review record, so it is a draft.

This programme does not promote existing documents. It records their actual
state in `docs/documentation-audit/classification.csv` as `UNDECLARED`, and
leaves promotion to the eventual owners.

## 5. Reconstructing a missing decision record

The repository cites 28 ADR identifiers with no corresponding documents. The
temptation is to write them from the code comments that cite them. Do not.

If an ADR genuinely exists in history:

1. Recover the original text from the canonical repository or its history.
2. Verify the sections cited in code match the recovered text.
3. Restore it with its **original** decision date and approver, and
   `status: ARCHIVED` if it is no longer current practice.
4. Record the recovery in the document's revision history, naming the commit it
   was recovered from.

If it does not exist — or cannot be recovered:

1. Create a **new** ADR with a new identifier.
2. State in the new ADR that it supersedes the *references* to the missing
   decision, not the missing document.
3. Mark all citing code comments for update in one reviewed change.
4. **Do not** backdate it, invent an approver, or claim it ratifies prior
   practice.

A reconstructed-then-forged approval is worse than a documented absence,
because it makes an unauthorized decision look ratified.

## 6. Retention

Nothing is deleted. A retired document moves to `ARCHIVED` and stays.

Rationale: `docs/engineering/` and `docs/audits/` contain the only record of
what was actually verified during KF00–KF23. Deleting a stale page destroys
evidence that a later auditor may need to understand why a decision was made.

The only deletions this governance permits are of **generated output** under
`docs/documentation-audit/` and `docs/registry/documents.json`, which are
regenerated by their tooling and hold no unique information.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Initial lifecycle at commit `7bf91e3` |
