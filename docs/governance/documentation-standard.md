---
doc_id: KELSON-GOV-002
title: Documentation Standard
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
related_evidence:
  - docs/documentation-audit/inventory.csv
related_releases: []

review_cycle: on-change
---

# Documentation Standard

How a page in `docs/` is structured, titled, worded and evidenced.

## 1. Format

**Canonical authoring format: plain Markdown** (CommonMark plus the GitHub
tables, task lists, fenced code and frontmatter the repository already uses).

This is a deliberate decision, recorded here rather than left implicit:

- All 253 existing documents are `.md`. A format change would either invalidate
  them or force a mechanical rewrite that adds no engineering value.
- The repository's own Rust gate `cargo xtask docs-test` extracts fenced
  `rust` blocks from Markdown. Switching format would break the one doc-test
  mechanism that exists.
- MDX, Docusaurus and MkDocs are **not** adopted in this increment. Selecting a
  publishing framework is a separate decision requiring a build that can be
  verified in this environment.

Markdown extensions that render as noise on a plain Markdown host (admonition
blocks, tab containers, JSX components) are not used.

## 2. Structure

Every governed document has, in this order:

1. **Frontmatter** — see [KELSON-GOV-003](document-metadata-schema.md).
2. **One `<h1>`** — matching `title`, with no trailing punctuation.
3. **A short lead** — two to four sentences stating what the page covers and
   what it does not. No throat-clearing.
4. **Body** — numbered `<h2>` sections for anything longer than roughly 60 lines.
5. **Revision history** — a table at the end.

### Heading rules

| Rule | Reason |
|---|---|
| Exactly one `<h1>` | Anchor stability and navigation |
| Never skip a level | `<h2>` → `<h4>` breaks outline tooling |
| Sentence case titles | Consistent scanning; `Subsystem failure modes`, not `Subsystem Failure Modes` |
| No punctuation at the end | Anchor cleanliness |
| Unique `<h2>` text within a page | Duplicate anchors make deep links ambiguous |

## 3. Claims and evidence

Every statement about the implementation carries one of two things: a
**source reference** or an **evidence tag**.

### Referring to source

Use repo-relative paths. A path that does not resolve is a documentation defect:

```markdown
The facade re-exports the published surface from `framework/keel/src/lib.rs`.
```

Line numbers are welcome where they aid verification, but they rot. Prefer the
symbol name: `PackageIndex::resolve_path` over `packages.toml:19`.

### Tagging evidence

| When you write | Tag with |
|---|---|
| "the file exists" | `SOURCE_PRESENT` |
| "the check passed" | `STATIC_PASS` or `UNIT_PASS` — only with a recorded run |
| "it was not executed" | `NOT_RUN` |
| "it cannot be executed here" | `BLOCKED` |
| "it was executed and failed" | `FAILED` |

Definitions in [KELSON-GOV-007](evidence-vocabulary.md).

**Never** write "works", "is production-ready", "supports", "complies" or
"aligned" without the tag or reference that substantiates it. `claims.toml`
already scans the compliance surface for exactly this and fails on an
affirmative posture with no enforced claim backing it.

## 4. Code examples

A Rust block must declare what it is. This mirrors
`xtask/src/docs_test.rs::classify`, which **refuses** an unclassified Rust
fence:

| Fence | Meaning |
|---|---|
| ```` ```rust,doc-test ```` | Compiles and runs against the fused `kelson` package |
| ```` ```rust,ignore ```` | Illustrative fragment; explicitly exempt |
| ```` ```rust ```` | **Refused** by the doc-test gate |

For other languages use a plain info string (`bash`, `toml`, `yaml`, `text`,
`mermaid`). Commands must be copy-pasteable and must name the tool:

```bash
cargo xtask dep-rules
python scripts/kf00_repo_audit.py --report target/kf00/repository-audit.json
```

Do not present a command as working unless it has been run or is copied
verbatim from a source that runs it. Mark an unverified command `NOT_RUN`.

## 5. Diagrams

Use **Mermaid source**. Never a screenshot, never an exported PNG.

Every diagram carries a heading, a one-line purpose, and — where the notation
is not self-evident — a legend below it. A diagram that has drifted from the
code is worse than no diagram; if you cannot verify it against source, label it
`PROPOSED`.

## 6. Tables

Tables for enumerable facts, not for prose. Keep them narrow enough to read
without horizontal scrolling. State units and the source of each column where
it is not obvious from the header.

## 7. Length and decomposition

A page over roughly 400 lines is usually two pages. Split along subject lines,
not at an arbitrary point. A subsystem page links to its deep specifications
rather than inlining everything.

Do not create a page that is only a list of links to pages that do not exist.
An empty page and a missing page are equally uninformative; a missing page at
least appears in `documentation-gap-register.csv`.

## 8. Voice

- State the thing. Drop the hedging when the evidence supports a claim, and drop
  the claim when it does not.
- Prefer active voice and present tense.
- No marketing adjectives: "enterprise-grade", "world-class", "blazing".
- No "simply", "just", "obviously".
- Name the limitation in the section that creates it, not in a closing caveat.

## 9. The evidence rule

The repository README states it and this standard adopts it:

> Source code and executable tests are the evidence base. Markdown claims, CSV
> matrices, lockfiles, generated inventories and comments are leads, not proof
> of behaviour.

Every page in `docs/` is a **lead**. The best it can do is point precisely at
evidence and describe honestly how far that evidence goes.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Initial standard at commit `7bf91e3` |
