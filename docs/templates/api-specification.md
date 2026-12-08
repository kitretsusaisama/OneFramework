---
doc_id: KELSON-TPL-011
title: API Specification Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - engineering
  - external-developer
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

# API Specification Template

An API specification defines a public surface precisely enough that a consumer can
code against it without reading the implementation, and precisely enough that the
implementation can change without breaking that consumer. It states the stability
tier, the preconditions, the postconditions, every error and the deprecation
policy.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Surface identity

| Field | Value |
|---|---|
| Surface | {{PLACEHOLDER}} |
| Kind | library crate / HTTP endpoint set / CLI / IPC protocol / event contract |
| Owner | {{PLACEHOLDER}} |
| Registry entries | `API-NNNN` |
| First published in | `REL-NNNN` |

## 2. Intended consumers

| Consumer | What they do with it | Can they tolerate breaking changes |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |

The answer to the right-hand column determines the stability tier, not the
author's preference.

## 3. Stability tier

State the tier and what it obliges.

| Tier | Promise | Breaking change requires |
|---|---|---|
| `experimental` | May change in any release, no notice | Nothing |
| `stable` | Backwards-compatible within the major version | A major version and a deprecation cycle |
| `frozen` | Never changes; superseded by a new surface | A new surface |

**Tier for this surface: `{{tier}}`.**

## 4. Signatures

One subsection per item when the surface is large; a single table when it is
small.

| Item | Signature | Stability | Since |
|---|---|---|---|
| {{PLACEHOLDER}} | `{{signature}}` | `{{tier}}` | `REL-NNNN` |

### Item — {{item name}}

- **Signature:** `{{signature}}`
- **Purpose:** {{PLACEHOLDER}}
- **Preconditions:** {{PLACEHOLDER}}
- **Postconditions:** {{PLACEHOLDER}}
- **Side effects:** {{PLACEHOLDER}}
- **Blocking:** yes / no

## 5. Types

| Type | Kind | Fields or variants | Semantics | Stability |
|---|---|---|---|---|
| {{PLACEHOLDER}} | struct / enum / trait / alias | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `{{tier}}` |

State for each type whether it is exhaustive: adding a variant or field to a
public enum or struct is a breaking change for exhaustive consumers and a
non-breaking one otherwise. Record which contract applies.

## 6. Errors

| Error | Condition | Recoverable | Consumer response | Stability |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no | {{PLACEHOLDER}} | `{{tier}}` |

State the error hierarchy and whether consumers may match exhaustively. State
whether a new error variant is a breaking change for this surface.

## 7. Preconditions and postconditions

| Item | Precondition | Consequence if violated | Postcondition |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | panic / error / undefined | {{PLACEHOLDER}} |

"Undefined behaviour" is never acceptable in a public contract; name what happens.

## 8. Compatibility policy

| Change | Classification | Notice required | Migration support |
|---|---|---|---|
| Adding a method with a default | compatible | none | none |
| Adding a required parameter | breaking | one minor release | migration guide |
| Removing a deprecated item | breaking | one major release | migration guide |
| Changing error variants | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Machine-checkable compatibility expectations belong in the surface registry and
its check; this table states the policy those checks encode.

## 9. Deprecation

| Item | Deprecated in | Replacement | Removal target | Migration note |
|---|---|---|---|---|
| {{PLACEHOLDER}} | `REL-NNNN` | {{PLACEHOLDER}} | `REL-NNNN` | {{PLACEHOLDER}} |

A deprecation with no removal target is a permanent second surface. Name the
release or do not deprecate.

## 10. Examples

Working examples in the surface's own language. A Rust block must declare whether
it is a doc-test or an illustrative fragment, because the documentation test gate
refuses an unclassified Rust fence.

```rust,ignore
// Illustrative only; replace with a compiled example.
{{example}}
```

## 11. Verification

| Claim | Check | Evidence term | Commit |
|---|---|---|---|
| The registry matches the source surface | `cargo xtask surface` | `{{evidence_term}}` | {{PLACEHOLDER}} |
| The examples compile | `cargo xtask docs-test` | `{{evidence_term}}` | {{PLACEHOLDER}} |
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | `{{evidence_term}}` | {{PLACEHOLDER}} |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
