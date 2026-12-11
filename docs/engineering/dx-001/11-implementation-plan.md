---
doc_id: KELSON-DX-006
title: "DX-001 11 — Implementation Plan"
document_type: executive
domain: developer-experience

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - product

classification: internal

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196

related_adrs:
  - ADR-0001
related_specs: []
related_packages: []
related_requirements:
  - RFC-DX-001
related_tests: []
related_evidence:
  - docs/engineering/dx-001/capability-inventory.json
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# DX-001 11 — Implementation Plan

RFC §58 orders the work by dependency. This plan does the same, and it names for
every item the command that proves it done — because the DX-0 baseline's central
finding is that this repository's work has been declared done without one.

## The ordering principle

The baseline found four defects that block everything else. Fixing any of them in
isolation would be wasted effort, because each hides the others:

- the generated app has no framework dependency (R-2), so no vertical slice can
  build on it;
- the CLI fabricates 28 results (R-1), so no developer can trust a green command;
- the register claims 69/69 PASSED on missing evidence (R-3), so no progress is
  visible;
- the facade does not compile as documented (R-4), so nothing external can start.

They are fixed together, and the proof for each is a receipt, not a document.

## Increment 1 — the evidence machine (T1) — DONE

| Deliverable | Proof |
|---|---|
| `tools/dx001/gate_evidence.py` | exits 2 on today's matrix, catching 21 unresolvable citations |
| `tools/dx001/capability_inventory.py` | 76 capabilities; refuses VERIFIED without a receipt |
| `tools/dx001/test_receipts.py` | disk-guarded lanes; records `NOT_RUN` rather than guessing |
| `docs/engineering/dx-001/00–11` | every figure traceable to one of the three scripts |

## Increment 2 — the CLI stops lying (T2)

| Work | Proof |
|---|---|
| clap front end; `--help`, `--version`, `--json`, `--no-interaction` | `kelson --help` exits 0, `kelson bogus` exits 2 |
| Documented exit codes 0/2/3/4/5/6 | a test per code |
| `new` name + destination + overwrite validation | negative tests: existing dir, `../evil`, reserved device name |
| 28 fabricated commands become honest | each carries `implementation_status: NOT_IMPLEMENTED`, exits 3 |
| `doctor` detects toolchain, target, env, config | positive test on a generated app; negative in an empty dir |
| `about` reads the real version | asserts against `Cargo.toml`, not a literal |

## Increment 3 — the generator produces a KELSON app (T4)

| Work | Proof |
|---|---|
| Generated manifest depends on the facade | generated `Cargo.toml` names `keel_framework` |
| Generated app boots `PreparedKeelApplication` | `tests/generated_app.rs`: build, serve, `GET /health` 200, shutdown |
| `config/app.toml` generated and validated | a bad config refuses boot |
| `--profile` accepts RFC §10 names | `minimal / modular / enterprise / worker / api-only`, old names aliased |
| `--starter name@channel` selects a real template | `.kelson/starter.lock` records the selected identity, version and digest |
| `make:*` emits resolvable imports | generated module compiles inside the generated project |

**Honest fallback:** if booting the facade from a generated app does not compile
out of tree, the scaffold keeps the working Axum form and the capability stays
`IMPLEMENTED_UNVERIFIED` with the compiler error attached. The plan does not
promise this compiles; it promises to find out.

## Increment 4 — the truth correction (T3)

| Work | Proof |
|---|---|
| 21 gates reclassified with an owner | `gate_evidence.py` exits 0 |
| `API-STABILITY.md` §7 matches what ran | cites the receipts |
| handbook claims that the CLI works corrected | no page presents a fabricated command as working |

## Increment 5 — external consumer (T5)

| Work | Proof |
|---|---|
| `qualification/external-consumer` | builds offline; tests green |
| import-boundary gate | `check_consumer.py`: only `keel_framework` + `keel_testkit` |

## Increment 6 — contract docs (T6)

`specs/public-api/*` (5 artifacts) and `docs/getting-started/*` (5 pages), each
citing the existing machinery rather than inventing a second source of truth, and
each command executed before being written down.

## What this plan does not include, and why

| Excluded | Reason |
|---|---|
| Linux qualification | No Linux host. `BLOCKED`, owner named. |
| Database certification | No server, no container runtime. `BLOCKED`. |
| Tenant-isolation adversarial suite | Needs a live database with RLS. `BLOCKED`. |
| Signing, SBOM, provenance | No key material, no signing toolchain. `BLOCKED`. |
| Installers | No artifact to install. `BLOCKED` behind the release path. |
| The business vertical slice (RFC §43) | Needs a database and a facade-consuming scaffold; neither exists yet. |
| Production beta (RFC §46) | Its entry criteria are unmet by construction. |
| Rewriting `kelson serve` into a real server | It is a control-plane operation, not a scaffold fix; it belongs with whoever owns the runtime's process model. The honest interim is exit 3. |

## Sequence and dependencies

```
T1 evidence machine  ──►  T3 truth correction
        │
        └──►  T6 contract docs  ──►  T5 consumer fixture
T2 CLI hardening  ──►  T4 generator  ──►  T5 consumer fixture
```

T1 and T2 start together; T3 and T6 unblock on T1; T4 on T2; T5 on T4 and T2.

## The rule that governs all of it

From RFC §66: a capability is not complete when the code is written. It is
complete when an independent developer can use it, and the receipt says so.

`docs/engineering/dx-001/capability-inventory.md` is regenerated after every
increment. If its `VERIFIED` count is still zero, no increment has finished —
including this one.

## Status

`DRAFT`. Increment 1 is complete and reproducible; increments 2–6 are in flight
under their named tasks.
