---
doc_id: EGHIL-GOV-011
title: Research Plans: Supersession Register
document_type: governance
domain: governance

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - executive

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: dfddd20534ac30f571a14196a54778ad71324adc

related_adrs: []
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence:
  - docs/research/research-extraction.json
  - docs/research/section-classification.csv
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Research Plans: Supersession Register

Three master plans exist for this project. All three are **untracked in git**.
They disagree with each other, and V9 contains a section titled *"Gap analysis:
where V8 stops short of production"* â€” so the newest plan explicitly critiques
the previous one.

This document records which plan governs what, so work can proceed against one
authority instead of three.

Generated evidence:
[`section-classification.csv`](section-classification.csv) (375 sections),
[`research-extraction.json`](research-extraction.json).

## 1. The three plans, measured

| Plan | File | Bytes | Sections | Actual content |
|---|---|---:|---:|---|
| **V6** | `EGHIL-ONE-FRAMEWORK-CONSOLIDATED-MASTER-PLAN-V6 (1).md` | 381,705 | 234 | Scope, product outcome, programme sequencing |
| **V8** | `EGHIL-ONE-FRAMEWORK-PRODUCTION-ARCHITECTURE-SPEC-V8 (1).md` | 144,554 | 110 | Package layout, file responsibilities, kernel boundaries |
| **V9** | `Tab 1.md` | 163,999 | 31 | Engineering critique of V8, formal methods, authority-as-types |

375 sections, 690 KB, zero tracked in version control.

## 2. Recommended authority split

| Subject | Governing plan | Why |
|---|---|---|
| Scope, product outcome, programme sequence | **V6** | It is the consolidated plan; it contains the master table of contents |
| Package layout, kernel boundaries, file responsibilities | **V8** | It is the architecture specification; Â§3.1â€“3.4 define kernel responsibility |
| Engineering critique, correctness, formal verification | **V9** | It exists to critique V8; Â§1 is a gap analysis against it |

This split follows what each document actually contains rather than treating
"highest version number wins" as a rule. V9 is not a full replacement for V8 â€”
it is 31 sections critiquing a 110-section specification.

**This recommendation requires ratification.** Until then it is a proposal with
a stated basis, not an authority.

## 3. Section classification

Mechanical classification of all 375 sections (`python tools/research/extract.py`):

| Disposition | Sections | Meaning |
|---|---:|---|
| `UNVERIFIED` | 305 | Needs a human ruling; could not be settled mechanically |
| `ALREADY_TRUE` | 56 | Names only capabilities whose crates exist in source |
| `PLANNED` | 8 | Names capabilities with no implementation crate |
| `SUPERSEDED` | 6 | Plan-internal critique of an earlier plan |

By plan:

| Plan | Needs a human ruling |
|---|---:|
| V6 | 187 of 234 |
| V8 | 94 of 110 |
| V9 | 24 of 31 |

**The headline is the 305.** Over four fifths of the research corpus cannot be
verified against the tree mechanically. That is not a failure of the research â€”
much of it is design intent, policy, or governance, none of which a symbol
search can confirm. It is a statement about how much human judgement the
roadmap requires.

## 4. The six superseded sections

These describe earlier plans and are overridden by the plan that critiques them:

| Plan | Section |
|---|---|
| V6 | D.5 Enterprise operability |
| V6 | V3.4. Enterprise reliability and security contracts |
| V6 | V3.10. Evidence and production qualification system |
| V6 | V3.13. Acceptance criteria â€” measurable and non-negotiable |
| V6 | Final engineering verdict |
| V9 | 1. Gap analysis: where V8 stops short of production |

The V9 entry is the important one: it is the explicit criticism that makes
"V9 supersedes V8" false and "V9 critiques V8" true.

## 5. The eight planned items

Sections naming capabilities with no implementation crate:

| Plan | Section |
|---|---|
| V6 | 19. Implementation roadmap |
| V6 | 8.1 Dependency injection |
| V6 | 12.2 Supported transport roadmap |
| V6 | 25.1 Avoid meaningless aggregate scores |
| V6 | Repository sources inspected |
| V6 | V3.12. Implementation programme â€” sequence by prerequisite, not feature count |
| V6 | V.2 First external golden path (release blocker) |
| V6 | Consolidation source map |

`8.1 Dependency injection` is the notable one, and it is **verified, not just
classified**. There is no DI crate:

- No `eghil-di`, `eghil-inject` or `eghil-container` exists in `platform/` or
  `crates/`.
- `platform/eghil-composition` declares itself as "Eghil Application Composition
  Manifest (ACM), deterministic resolver, C0-C5 extension precedence, and delta
  graphs" â€” that is an **extension resolver**, not a service container.
- Its only public entry points are `resolve_extensions()` and `resolve()`.
  There is no `register`, `provide`, `bind` or `singleton`.

So a developer arriving from Laravel, Symfony or Spring Boot â€” all of which
have first-class service containers â€” finds no equivalent. This is a genuine
capability gap, and it is a design decision that must be made rather than a
missing implementation to be filled in:

Rust's type system makes runtime DI largely unnecessary and often harmful
(`Arc<dyn Trait>` everywhere, runtime resolution errors, untyped lookup). The
idiomatic answer is compile-time composition through constructor parameters.
That is a defensible position â€” but it must be **stated as the decision**, with
the ergonomic consequences acknowledged, rather than left implicit. Right now
the research describes a facility, the tree has not built it, and no document
says why.

**Recommendation:** record an ADR declaring compile-time composition as the
EGHIL position, describe the pattern in the developer guide with a worked
example, and mark research Â§8.1 obsolete. If a runtime container is genuinely
wanted for dynamic plugins, scope it to that boundary only.

## 6. What must happen

1. **Ratify the authority split in Â§2**, or substitute a different one. This is
   a human decision and it is the gate on everything else in this document.
2. **Track the three plans in git.** They are currently untracked, which means
   they can disappear with a `git clean` and no tool can audit them.
3. **Rule on the 305 `UNVERIFIED` sections.** Triage them by subject and assign
   each to a track: build it, or record it as out of scope. This is substantial
   human work and cannot be automated.
4. **Resolve `8.1 Dependency injection`** â€” either commission the component or
   record that composition via `eghil-composition` is the decision and the
   research section is obsolete.

## 7. Honest status

| Claim | Term |
|---|---|
| Three plans exist, 375 sections, all untracked | `STATIC_PASS` |
| 56 sections name only capabilities that exist in source | `STATIC_PASS` |
| 6 sections are plan-internal critique | `STATIC_PASS` |
| The authority split in Â§2 is correct | **`PROPOSED`** â€” needs ratification |
| V9 supersedes V8 | **`CONTRADICTED`** â€” V9 critiques V8, it does not replace it |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Extraction and classification of all 375 sections; authority split proposed |
