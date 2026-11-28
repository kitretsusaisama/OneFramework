# RF05 — Runtime Authority Map

## Decision principle

“One runtime” means one authoritative owner per runtime responsibility, not one giant crate and not one process-global object that owns every state machine.

## Source-backed logical responsibilities

| Package | Observed responsibility | P0 decision |
|---|---|---|
| `crates/runtime` | Runtime execution umbrella; request/serving, routing, WASM host calls and generation lifecycle appear in its source tree | Candidate serving/runtime owner; verify consumers and exact scope |
| `platform/keel-engine` (`keel-execution` alias) | Operation execution engine, execution units, idempotency and command execution | Candidate operation-execution owner; keep distinct from HTTP serving |
| `platform/keel-lifecycle` | Provider lifecycle, phase ordering, boot, registry freeze and shutdown | Candidate provider-lifecycle authority |
| `platform/keel-application-host` | Public host boot wrapper over lifecycle; reserved health/readiness/plan/module endpoints | Candidate single application host boot authority |
| `platform/keel-registry` | Manifest discovery, graph validation, route planning and canonical application plan | Candidate application declaration/plan authority |
| `platform/keel-runtime-control` | Distributed serving bridge, activation, serving admission, fleet trust and fencing | Control-plane/coordination authority; must not own serving state |
| `platform/keel-runtime-data-plane` | Runtime snapshot/data-plane representation | Immutable runtime data contract; no activation authority |
| `crates/control` | Fleet, rollout, desired state and broader control-plane orchestration | Must be reconciled with `keel-runtime-control` at capability level |
| `crates/application` | Separate application builder and lifecycle engine, application plan and outbox interfaces | High-risk overlap; disposition remains REVIEW_REQUIRED pending semantic/consumer audit |

## Required authority contract

- Application host lifecycle: one process-level provider boot/readiness/drain/shutdown owner.
- Operation execution: one engine contract for command/query invocation, transaction/idempotency context and result mapping.
- Serving: one ingress/router path pins one validated generation for the complete request lifetime.
- Generation: one immutable generation identity and one activation/retirement protocol; no parallel mutable generation maps with independent truth.
- Control plane: durable candidate approval, activation intent, fencing, commit and recovery.
- Data plane: consumes verified immutable snapshots; cannot self-authorize activation.

## High-risk overlap findings

1. `crates/runtime` and `platform/keel-engine` both contain engine-like concepts, but their observed consumers suggest different layers. Prove the distinction with a call graph and behavior tests.
2. `crates/application` contains its own application lifecycle engine while `keel-lifecycle` and `keel-application-host` also implement provider boot/shutdown. This is not safe to resolve by name-based deletion.
3. `crates/control` and `keel-runtime-control` overlap in fleet/generation/activation vocabulary. Map each durable state machine and authoritative store before consolidation.
4. `crates/runtime/generation` and `keel-runtime-control`/`keel-runtime-data-plane` need an explicit generation identity, snapshot and activation contract.

## RF05 test cases

| ID | Scenario | Expected result |
|---|---|---|
| RUN-001 | Start host with providers in dependency order | Deterministic phase/dependency order |
| RUN-002 | Mandatory provider init failure | Startup refuses; already-started providers roll back in reverse order |
| RUN-003 | Optional provider failure | Host readiness exposes degraded state; no false healthy status |
| RUN-004 | Request begins before generation cutover | Request remains pinned to its original generation |
| RUN-005 | Request begins after committed cutover | Request observes only the new generation |
| RUN-006 | Stale activation/fencing token | Rejected without mutating authoritative generation |
| RUN-007 | Two concurrent activation requests | Exactly one durable winner; loser is idempotently rejected/reconciled |
| RUN-008 | Process crashes before activation commit | Recovery retains prior active generation |
| RUN-009 | Process crashes after durable commit before acknowledgement | Recovery reports committed generation; retry does not double-activate |
| RUN-010 | Control-plane unavailable | Serving continues only under the documented current lease/grant policy; no new unauthorized activation |
| RUN-011 | Data-plane snapshot digest mismatch | Snapshot rejected and host remains on last verified generation |
| RUN-012 | Host drain with in-flight requests | New admission stops; in-flight work drains within deadline |
| RUN-013 | Duplicate lifecycle engine attempts to boot same host | Composition guard refuses second authority |
| RUN-014 | Cross-package generation state divergence | Conformance detects mismatch between control, serving and data-plane views |

## Acceptance

RF05 is not closed until a single authority map is ratified, every runtime state machine has one durable owner, and multi-process crash/replay/fencing tests pass on both database adapters where applicable.
