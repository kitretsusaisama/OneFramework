---
doc_id: KELSON-TPL-026
title: Package Readme Template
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

# Package Readme Template

A package readme is the front page of one crate or package: what it is for, how to
add it, how to use it, what it guarantees, and where the rest of its documentation
lives. It is written for a developer who has arrived from a search result and has
thirty seconds to decide whether this package solves their problem.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Purpose

One paragraph: what problem this package solves, and for whom.

{{PLACEHOLDER}}

| Field | Value |
|---|---|
| Package | `{{package}}` |
| Path | `{{path}}` |
| Layer | {{PLACEHOLDER}} |
| Stability | experimental / stable / frozen |
| Specification | `SPEC-NNNN` |

## 2. Installation

```toml
{{package}} = { path = "{{path}}" }
```

State any feature flags, optional dependencies or toolchain requirements, and the
minimum supported toolchain version.

```bash
{{install or verify command}}
```

Commands must be copy-pasteable. Mark any command that has not been run
`NOT_RUN`.

## 3. Quickstart

The shortest complete example that does something useful and compiles.

```rust,ignore
// Illustrative only; replace with a compiled example.
{{example}}
```

Rust fences must be classified: `rust,doc-test` for something the documentation
test gate compiles and runs, `rust,ignore` for an illustrative fragment. An
unclassified Rust fence is refused by the gate.

## 4. Concepts

The two or three ideas a reader must hold in mind to use the package correctly.

| Concept | Meaning | Why it exists |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 5. Usage

### {{task 1}}

```rust,ignore
{{example}}
```

### {{task 2}}

```rust,ignore
{{example}}
```

## 6. What this package guarantees

| Guarantee | Scope | Verified by |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | `TEST-NNNN` / `{{evidence_term}}` |

## 7. What this package does not do

| Not provided | Belongs in |
|---|---|
| {{PLACEHOLDER}} | `{{package}}` |

The exclusion list is as useful as the feature list: it stops a reader from
adopting the package expecting this bounds check, this retry, or this caching.

## 8. Public surface

| Item | Kind | Stability | Documentation |
|---|---|---|---|
| {{PLACEHOLDER}} | fn / type / trait | `{{tier}}` | `API-NNNN` |

## 9. Errors

| Error | Cause | Recovery |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 10. Performance

| Property | Value | Measured |
|---|---|---|
| Typical operation cost | {{PLACEHOLDER}} | `{{evidence_term}}` |
| Allocations per call | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Memory footprint | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 11. Compatibility

| Aspect | Supported |
|---|---|
| Compiler version | {{PLACEHOLDER}} |
| Platforms | {{PLACEHOLDER}} |
| Features | {{PLACEHOLDER}} |

## 12. Related documentation

| Document | Purpose |
|---|---|
| `SPEC-NNNN` | Engineering specification |
| `OPS-NNNN` | Operational runbook |
| {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 13. Contributing and ownership

| Field | Value |
|---|---|
| Accountable owner | {{PLACEHOLDER}} |
| Review requirements | {{PLACEHOLDER}} |
| Test command | `{{command}}` |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
