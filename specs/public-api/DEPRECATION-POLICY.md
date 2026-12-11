---
doc_id: EGHIL-DX-014
title: Deprecation Policy
document_type: governance
domain: developer-experience

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - external-developer

classification: public

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196fa90b1cafc3ebcefda0243a5e8a0472ec

related_adrs:
  - ADR-0021
  - ADR-0031
related_specs: []
related_packages:
  - eghil
  - eghil-cli
related_requirements:
  - BR-0001
related_tests: []
related_evidence:
  - docs/API-STABILITY.md
  - platform/eghil-contracts/api-registry.toml
  - platform/eghil-contracts/src/api_registry.rs
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Deprecation Policy

How an API is retired in this repository: the `deprecated` tier, the executable
codemod that must accompany it, and the K11 rule that makes removal conditional
on shipping the rewrite.

**Authority.** `docs/API-STABILITY.md:82-99` states the rule;
`platform/eghil-contracts/src/api_registry.rs` implements the parser and its
refusals; `xtask/src/surface.rs` and `xtask/src/main.rs` enforce it in two
separate gates. This page is the index — it does not replace those.

## 1. The rule (K11)

> An API that is deprecated — about to be removed or renamed — **must** carry at
> least one executable adaptation rule.

The rule is stated three times in the tree, deliberately, because each statement
guards a different reader:

| Location | Form |
|---|---|
| `platform/eghil-contracts/api-registry.toml:19-31` | the registry header, shown to whoever edits the file |
| `docs/API-STABILITY.md:82-99` | the policy prose, for reviewers |
| `platform/eghil-contracts/src/api_registry.rs:154-160` | the parser refusal, for the machine |

An "executable adaptation rule" is a **codemod**: literal `find` → `replace`
data applied to a named project file. It is never code and never prose
(`platform/eghil-contracts/src/api_registry.rs:7-10`).

## 2. The mechanism: `[[api.adaptations]]`

A `deprecated` registry entry carries one or more adaptation rules. The full
field set, from `platform/eghil-contracts/src/api_registry.rs:33-64`:

```toml
[[api]]
id = "CFG-API-0002"
api = "eghil_config::LegacyKey"
stability = "deprecated"          # required for K11 to fire
introduced = "0.1"
deprecated = "0.2.0"              # the version that deprecated it
replacement = "eghil_config::NewKey"   # successor
breaking_version = "1.0.0"        # next major allowed to remove it
surface = "workspace"

[[api.adaptations]]
id = "CFG-ADAPT-0001"        # unique codemod id, unique across the whole registry
adr = "0021"                 # ADR under specs/ADR that approved the change
file = "eghil.toml"         # project-relative, or "*" for source files
find = "old_key = true"      # exact literal, non-empty
replace = "new_key = true"   # exact literal; empty deletes the match
since = "0.2.0"              # optional: first version already using the new spelling
dimension = "profile"        # optional: boot-contract dimension the rewrite may move
note = "why this rewrite exists"
```

> The entry above is an **illustrative shape**, not a shipped record. The
> repository currently contains **zero** `deprecated` entries; see §6.

### 2.1 Field-by-field, with the refusal each one triggers

Every row below is a refusal implemented in
`platform/eghil-contracts/src/api_registry.rs` (`validate_adaptation`, lines
172-226) or `xtask/src/surface.rs` (lines 363-380).

| Field | Constraint | Refusal if violated |
|---|---|---|
| `id` | non-empty, unique across the whole registry | `adaptation with an empty id` / `duplicate adaptation id` |
| `adr` | non-empty; must resolve under `specs/ADR` | `carries no ADR reference` / `references ADR …, which does not resolve` |
| `file` | non-empty; may not escape the project root | `names no file` / `targets …, which escapes the project root` |
| `find` | non-empty | `has an empty find (it would rewrite every byte)` |
| `since` | `MAJOR.MINOR.PATCH` when present | `declares since …, expected MAJOR.MINOR.PATCH` |
| `dimension` | one of 9 declared gate dimensions | `declares unknown contract dimension` |
| `adaptations` (list) | ≥1 when `stability = "deprecated"` | `deprecated without an executable adaptation rule` |

The nine permitted dimensions (`api_registry.rs:21-31`) are `graph`, `routes`,
`views`, `events`, `capabilities`, `config`, `profile`, `migrations`,
`packages`. A rewrite that is expected to be contract-neutral omits `dimension`
entirely; the upgrade gate enforces that claim.

The empty-`find` refusal deserves its own sentence: `find = ""` would match
every position in every file, so it is refused at parse time rather than being
allowed to rewrite the whole project.

## 3. The two gates

K11 is checked twice, from two directions, so a contributor cannot miss it by
running only the "obvious" command.

| Gate | Command | What it checks |
|---|---|---|
| Surface | `cargo xtask surface` | `deprecated` entry with no adaptation rule (`surface.rs:375-380`); unknown tier; duplicate id/path |
| Analyzer | `cargo xtask dep-rules` | the same property plus ADR resolution, on the `api-adaptations` line (`xtask/src/main.rs:394-402`) |

`xtask/src/main.rs:443-449` composes the surface check from both halves —
`surface::graph_violations` (the `SURFACE-ENGINE-LEAK` closure fence) and
`surface::registry::violations` (the bijection) — and `dep-rules` calls it too
(`xtask/src/main.rs:428-439`), so the ordinary analyzer gate runs both.

## 4. Rule → gate → measured status

| # | Rule | Enforcing command | Status on 2026-12-10 |
|---|---|---|---|
| P1 | A `deprecated` entry without an adaptation rule is refused | `cargo xtask surface`, `cargo xtask dep-rules` | **measured: vacuously clean.** `surface: clean (closure and registry)` and `api-adaptations: clean`; both are clean because **0** deprecated entries exist. The rule has no subject in this tree. |
| P2 | An adaptation rule's ADR resolves under `specs/ADR` | `cargo xtask dep-rules` (`api-adaptations`) | **measured: no subject** — no rules exist to resolve |
| P3 | An adaptation rule may not address a path outside the project root | parse-time refusal in `api_registry.rs:206-216` | **implemented and unit-tested, never exercised on shipped data** |
| P4 | An empty `find` is refused | parse-time refusal in `api_registry.rs:188-193` | as P3 |
| P5 | Adaptation ids are unique across the registry | parse-time refusal in `api_registry.rs:162-167` | as P3 |
| P6 | An unknown `dimension` is refused | parse-time refusal in `api_registry.rs:217-225` | as P3 |

**The honest summary: K11 is implemented, tested against synthetic input, and
has never fired on real data.** `platform/eghil-contracts/src/api_registry.rs`
contains unit tests at lines 340-360 that build a synthetic registry with one
adaptation rule and assert it parses with `dimension = Some("profile")`. That
proves the parser works. It does not prove the policy is being followed, because
nothing has been deprecated yet.

## 5. The removal itself

`api_registry.rs:77-82` defines the removal metadata a deprecated entry must
carry alongside its codemod:

| Field | Meaning |
|---|---|
| `deprecated` | the version that deprecated the API |
| `replacement` | the successor API |
| `breaking_version` | the next major version allowed to remove it |

Under `docs/API-STABILITY.md:76`, a `deprecated` item is "still present,
scheduled for removal", with removal at the next major. The `breaking_version`
field makes that schedule explicit per entry rather than implied by the tier.

Version-window semantics: a rule fires only while upgrading **from** an older
version **to** `since` or later. When `since` is omitted, the parent entry's
`deprecated` version is the window start (`api_registry.rs:49-53`). This prevents
a codemod from being applied to a project that already uses the new spelling.

## 6. What is not enforced, and is stated as such

1. **Zero deprecated entries exist.** The registry has 58 entries: 13 `stable`,
   6 `beta`, 39 `experimental`, **0 `deprecated`**. Every K11 check above is
   therefore passing without having examined anything.
2. **No codemod has ever run against a real project.** `eghil upgrade` reads
   the registry, but no upgrade has been executed here.
3. **`SPEC-001` / SDK-006 ("Codemod run report") is claimed `PASSED` in
   `conformance/acceptance-matrix.csv`** with evidence `sdk-fixture.json`. Given
   that no deprecated entry exists, a "codemod run" gate cannot have exercised a
   real adaptation rule. That row should be read with suspicion; the DX-0
   evidence engine (`tools/dx001/gate_evidence.py`) is the machinery that
   resolves such rows, and it currently exits `2` with 21 unresolvable gates
   (none of them SDK-006, which resolves).
4. **Document lifecycle is not capability lifecycle.**
   `docs/governance/document-lifecycle.md` defines how a *document* is
   superseded. `docs/compatibility/README.md:150-155` records that nothing
   defines how a *capability* is retired. K11 governs the registry entry; the
   broader process is still a gap.

## 7. Worked example of what a compliant deprecation would look like

Not run, not shipped — a shape for the first person to do it.

1. Add a `deprecated` entry to `platform/eghil-contracts/api-registry.toml` with
   `introduced`, `deprecated`, `replacement` and `breaking_version`.
2. Add at least one `[[api.adaptations]]` rule with a real `adr` that resolves
   under `specs/ADR`.
3. Run `cargo xtask surface` — it must stay clean, and will now actually
   evaluate the K11 branch for the first time.
4. Run `cargo xtask dep-rules` — `api-adaptations: clean` must mean *checked and
   clean*, not *nothing to check*.
5. Record the change in `docs/API-STABILITY.md` §6 under a `### <version>`
   heading, because that file is where a deprecation decision is written down
   (`docs/API-STABILITY.md:145-157`).

## 8. Acceptance criteria

- [ ] At least one `deprecated` registry entry exists with a real adaptation
      rule, so K11 is exercisable
- [ ] `cargo xtask surface` and `cargo xtask dep-rules` both report clean **with
      a non-zero deprecation count**, proving the branch ran
- [ ] A codemod has been applied to a fixture project and the result recorded
- [ ] SDK-006's `PASSED` claim is re-derived from a real codemod run
- [ ] An owner is assigned

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-10 | 1.0.0 | Authored against commit `4f97196`; registry deprecation count and gate output measured in-session |
