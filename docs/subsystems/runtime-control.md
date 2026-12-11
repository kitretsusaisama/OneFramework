---
doc_id: EGHIL-SUB-009
title: Runtime Control Plane Subsystem
document_type: subsystem
domain: subsystem

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - operations
  - security

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs:
  - ADR-0015
  - ADR-0047
related_specs: []
related_packages:
  - control
  - eghil-runtime-control
  - eghil-runtime-data-plane
  - eghil-deployment
related_requirements: []
related_tests: []
related_evidence:
  - docs/architecture/KF18-DISTRIBUTED-SERVING-ACTIVATION.md
  - docs/architecture/KF19-FLEET-MEMBERSHIP-AND-LEGACY-RETIREMENT.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Runtime Control Plane Subsystem

How a new version of an application becomes the version a server is running,
without rebuilding or restarting the process.

**Implementation status: `SOURCE_PRESENT`.** `platform/eghil-runtime-control` is
13,903 lines across 20 files with 94 `#[test]` functions — the largest and most
tested subsystem in the tree. No multi-node run is recorded.

## 1. Executive summary

The control plane validates a candidate generation, then activates it. A
generation is an immutable runtime plan. Requests are pinned to the generation
they started on, so an activation never affects in-flight work.

`ADR-0047` (no document) makes `platform/eghil-runtime-control` the activation
authority. `ADR-0015` (no document) is cited by activation, rollout and the cell
model.

## 2. The two planes

| Plane | Does | Must not |
|---|---|---|
| Control plane | Validates and activates candidates; coordinates rollout | Mutate data-plane state through undocumented imports |
| Data plane | Executes the active generation; serves requests | Change which generation is active |

`ARCHITECTURE_CONSTITUTION.md` principle **A-04** states this separation
explicitly. It is a boundary about *authority*, not about code layout.

## 3. Activation invariants

These are the properties that make hot activation safe:

| Invariant | Meaning | How it would be proven |
|---|---|---|
| An invalid candidate leaves the active generation unchanged | Failure is inert | Fault injection at each validation step |
| Each request is pinned to exactly one generation | No mid-request swap | Concurrency stress with activation during load |
| A stale revision or lower epoch is rejected | Replay protection | Replay a superseded candidate |
| Crash at every journal/publication boundary recovers permitted state | Durability | Kill at each boundary, restart, inspect |
| Old generation resources held while pins remain | No use-after-free | Long-request test across activation |

These map to `RUN-001` … `RUN-005` in `conformance/acceptance-matrix.csv`, all
marked `PASSED`. **That file carries no evidence** (see `docs/quality/README.md`).
All five are therefore `NOT_RUN` here.

The `RUN-004` row — "crash at every journal/publication boundary" — is the most
demanding and the most valuable. It requires killing the process at every
possible point, which is precisely what a unit test cannot do.

## 4. Generations and the no-rebuild claim

The "no-rebuild" model means an application change is delivered as a new
generation rather than a new binary. Whether that claim holds depends on
observing that the compiler and linker did **not** run and that the artifact
identity is unchanged.

`xtask/src/zero_build_trace.rs` exists, citing `AGENTS.md §2.3`. `AGENTS.md` is
not in this tree — `docs/refactor/P0/RF02/MISSING-AUTHORITY-REFERENCES.md`
records that. So the no-rebuild evidence mechanism cites a missing authority.

`README.md` is explicit: "No-rebuild claims require observed
compiler/linker process evidence and artifact identity checks." No such evidence
is recorded here.

## 5. Fleet and rollout

`docs/architecture/KF19-FLEET-MEMBERSHIP-AND-LEGACY-RETIREMENT.md` and
`docs/operations/KF19-ROLLOUT-AND-LEGACY-RETIREMENT.md` describe fleet
membership and legacy retirement. They are KF-era records, retained as evidence,
with no metadata.

Fleet behaviour is a distributed-systems property: it requires multiple real
nodes. **`NOT_RUN`**, and unavoidably so without a fleet.

## 6. Failure modes

| Failure | Expected | Verified |
|---|---|---|
| Candidate fails validation | Active generation unchanged | No |
| Control plane unreachable | Data plane keeps serving the current generation | No |
| Two control planes disagree | One loses; no split brain | No |
| Activation during a long request | Request finishes on its pinned generation | No |
| Crash between journal and publication | Recovers to a permitted state | No |
| Stale epoch replay | Rejected | No |
| Fleet node partitioned | Membership converges, no dual authority | No |

## 7. Why this subsystem is the one to test first

It has 94 test functions — the most in the tree — and the highest concentration
of properties that are decidable with a single machine and a Docker Compose
database. Several `RUN-*` gates need only one process that is killed and
restarted.

If a first qualification effort is funded, this is the subsystem where it buys
the most.

## 8. Known limitations

1. `ADR-0015` and `ADR-0047` — the decisions defining activation authority — have
   no documents.
2. `AGENTS.md`, cited by `zero_build_trace.rs`, is absent; the no-rebuild
   evidence mechanism rests on a missing authority.
3. No multi-node run exists, so fleet claims are untested by construction.
4. The acceptance matrix's five `RUN-*` rows are unbacked.

## 9. Open risks

| Risk | Severity |
|---|---|
| Split-brain in a partitioned fleet could produce dual authority | **Critical** |
| All five activation invariants unverified | High |
| No-rebuild claim has no evidence mechanism with a live authority | High |
| No owner | High |

## 10. Implementation references

| Path | What |
|---|---|
| `platform/eghil-runtime-control/src/activation.rs` | Activation |
| `platform/eghil-runtime-control/src/rollout.rs` | Rollout |
| `platform/eghil-runtime-control/src/serving_bridge.rs` | Serving integration |
| `platform/eghil-runtime-data-plane/src/cell.rs` | Cell model |
| `platform/eghil-runtime-data-plane/src/snapshot.rs` | Snapshot |
| `crates/control/src/activation/` | Control-plane activation |
| `xtask/src/zero_build_trace.rs` | No-rebuild evidence (cites missing `AGENTS.md`) |
| `docs/architecture/KF18-*`, `KF19-*` | Forward design records |

## 11. Acceptance criteria

- [ ] `RUN-001` invalid candidate leaves active generation unchanged (fault injection)
- [ ] `RUN-002` each request pinned to one generation (concurrency stress)
- [ ] `RUN-003` stale revision / lower epoch rejected (replay)
- [ ] `RUN-004` crash at every journal boundary recovers (kill matrix)
- [ ] `RUN-005` old generation resources held while pins remain
- [ ] `RUN-006` expired high-risk policy fails closed during control-plane outage
- [ ] A multi-node fleet test, or an explicit statement that fleet is unsupported
- [ ] An owner assigned

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Authored from source at `7bf91e3`; activation invariants NOT_RUN |
