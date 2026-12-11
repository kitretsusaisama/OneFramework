---
doc_id: EGHIL-ARCH-006
title: Architecture Decision Record Register
document_type: architecture
domain: architecture

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - security
  - auditor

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
  - docs/documentation-audit/adr-citation-matrix.csv
  - docs/documentation-audit/implementation-status-conflicts.csv
related_releases: []

review_cycle: on-change
---

# Architecture Decision Record Register

Every ADR identifier the source tree cites, ranked by how much code depends on
it, with the status of the document that should exist.

**33 identifiers are cited. Zero ADR documents exist.**

The counts below are generated, not counted by hand:

```bash
python tools/docs/doc_audit.py
# -> docs/documentation-audit/adr-citation-matrix.csv
```

## 1. The finding

`specs/ADR/` does not exist. No file matching `NNNN-*.md` is present there, and
`tools/ci/adr-index.sh` gates on `specs/ADR/README.md` — which also does not
exist. That gate would fail the moment anything ran it, and nothing does.

The citations span every layer of the tree: `Cargo.toml`, `deps-policy.toml`,
`platform/eghil-contracts/api-registry.toml`, `config/*.toml`, and Rust across
`crates/`, `platform/`, `framework/`, `tooling/`, `xtask/`, `conformance/`,
`automation/` and `examples/`.

Recorded as `CONFLICT-002`, severity `BLOCKER`, in
`docs/documentation-audit/implementation-status-conflicts.csv`.

## 2. Why this register does not fill the gap

The obvious move is to reconstruct an ADR per identifier from the comments that
cite it. That produces documents that look authoritative and are one
implementer's guess at what a decision said.

An ADR records **what was decided, by whom, when, and why** — including the
alternatives rejected and the conditions for revisiting. None of that is
recoverable from a citation comment. A fabricated ADR would:

- make an unratified decision look approved;
- destroy the evidence that it was never recorded;
- mislead the next engineer into treating a paraphrase as the decision.

So this register records the **absence** precisely.
`docs/governance/document-lifecycle.md` § Reconstructing a missing decision
record defines the only acceptable ways to close it.

## 3. The identifiers, by dependency weight

`cites` is the number of distinct source files that reference the identifier.
High counts mean more code rests on an undocumented decision — those are the
ones to recover first.

| ADR | Cites | What the citing code treats it as |
|---|---:|---|
| `ADR-0022` | 27 | Package naming and the `eghil-*`/`eghil-*` split |
| `ADR-0020` | 26 | The WASM module seam — handlers cross it rather than linking statically |
| `ADR-0051` | 23 | `crates/kernel` stays async-free; stepping stones retire only once replaced and verified |
| `ADR-0052` | 20 | Cited across `Cargo.toml`, `deps-policy.toml`, `xtask`, `crates/kernel`, `crates/runtime`, `examples/` |
| `ADR-0031` | 15 | The public boot path over `eghil-lifecycle`; facade/fixture boundary |
| `ADR-0032` | 15 | Facade surface and SDK fixture boundary |
| `ADR-0028` | 14 | Context/runtime-control wiring; `deps-policy.toml` |
| `ADR-0029` | 14 | `unsafe_code = "forbid"` as the workspace default |
| `ADR-0034` | 11 | `ring` as a direct dependency for Ed25519 attestation; dependency cap 26 → 27 |
| `ADR-0019` | 9 | Module/registry loading path |
| `ADR-0024` | 9 | Every workspace member declares a topology class |
| `ADR-0027` | 8 | Application plan equivalence; registry plan model |
| `ADR-0033` | 7 | Core error taxonomy and WASM imports |
| `ADR-0009` | 6 | Development configuration profile |
| `ADR-0015` | 6 | Runtime control: activation, rollout, cell model |
| `ADR-0007` | 5 | HTTP/JSON:API response and error layer |
| `ADR-0021` | 5 | Views, notifications and facade re-exports |
| `ADR-0047` | 5 | `platform/eghil-runtime-control` is the activation authority |
| `ADR-0053` | 5 | The async half of the lifecycle lives in `crates/application` |
| `ADR-0030` | 3 | Performance ledger and benchmark harness |
| `ADR-0023` | 3 | Registry containment |
| `ADR-0048` | 3 | Adapter database bridge and dependency policy |
| `ADR-0050` | 3 | Connection pooling and MySQL transaction bridge |
| `ADR-0008` | 2 | Demo HTTP integration surface |
| `ADR-0014` | 2 | Runtime data-plane snapshot and console |
| `ADR-0046` | 2 | Operator tooling may hold privileged dependencies |
| `ADR-0049` | 2 | MySQL and PostgreSQL database bridges |
| `ADR-0010` | 1 | Console tooling |
| `ADR-0011` | 1 | Dependency policy |
| `ADR-0016` | 1 | WASM host |
| `ADR-0039` | 1 | Secret contracts |
| `ADR-0043` | 1 | Name inventory tooling |
| `ADR-0044` | 1 | Dependency policy |

**Every row has status `MISSING_DOCUMENT`.**

Numbers in the range 0007–0053 that are **not** cited anywhere:
`0012`, `0013`, `0017`, `0018`, `0025`, `0026`, `0035`, `0036`, `0037`,
`0038`, `0040`, `0041`, `0042`, `0045`. They may have existed and been
withdrawn, or never existed. Nothing in the tree distinguishes the two cases,
and this register does not guess.

## 4. The four ADRs that do exist

`docs/architecture/constitution/v2/ADRs/` holds four documents under a
**different** numbering scheme (`ADR-KF01-NNNN`), written during the KF01
governance pass:

| Document | Subject |
|---|---|
| `ADR-KF01-0001-authoritative-policy-sources.md` | Which files are authoritative |
| `ADR-KF01-0002-package-disposition-and-ownership.md` | Package disposition and ownership |
| `ADR-KF01-0003-transitional-dependency-exceptions.md` | Transitional dependency exceptions |
| `ADR-KF01-0004-architecture-conformance-in-ci.md` | Architecture conformance in CI |

These are real — and they are drafts supporting a constitution whose status in
`architecture-policy.toml` is `DRAFT_NOT_RATIFIED`. They cover none of the 33
cited identifiers.

Reconciling the two schemes is an owner's decision. This register renumbers
nothing.

## 5. What the citations reveal about intent

Without the documents, the citations still tell an auditor what the code
believes. These are **claims about intent**, not ratified decisions:

| Cited | Assertion in the citing code |
|---|---|
| `ADR-0020` | Application modules cross a WASM seam instead of being statically linked |
| `ADR-0024` | Every member declares a topology class, so the matrix covers the whole tree |
| `ADR-0029` | `unsafe_code = "forbid"` is the workspace default |
| `ADR-0031` | The public boot path sits over `eghil-lifecycle`; rustdoc-JSON is blocked |
| `ADR-0034` | `ring` is direct for Ed25519 attestation; cap raised 26 → 27 |
| `ADR-0046` | Operator tooling may hold privileged dependencies |
| `ADR-0047` | `platform/eghil-runtime-control` is the activation authority |
| `ADR-0051` | `crates/kernel` stays async-free |
| `ADR-0053` | The async lifecycle half lives in `crates/application` |

Use this table to know what to look for when documents are recovered. It is not
a substitute for them.

## 6. What would close this

1. **Recover** the originals from the canonical repository history, if they exist.
2. **Verify** each cited section against the recovered text.
3. **Restore** them with their original identifiers, dates and approvers.
4. Where recovery is impossible, **write new ADRs** with new identifiers that
   explicitly supersede the *references*, not the missing documents.
5. Update every citing comment in one reviewed change.
6. Wire an ADR index gate into CI so the gap cannot reopen silently.

Until step 3 or 4 happens, every architectural constraint in this repository
rests on an uncited authority. `ADR-0022` alone is cited by 27 files. That is
the single largest governance gap in the tree.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Register created at commit `7bf91e3`; 33 identifiers recorded as MISSING_DOCUMENT, ranked by citation count |
