# KF19 — Authoritative Fleet Membership and Legacy Bridge Retirement

**Status:** Source implementation increment; production qualification remains open.  
**Date:** 2026-11-26  
**Depends on:** KF17 durable activation authority, KF18 serving-node ledger and admission leases.

## 1. Objective

KF18 made activation and admission durable per serving process. It did not prove that the set of serving processes was complete, and it did not prevent a default build from still exposing the old process-local `ServingBridge` path.

KF19 adds an authoritative roster for each activation authority, versioned membership transitions, a sticky legacy-bridge retirement seal, and a gate that prevents KF17 cutover while the fleet roster or serving lifecycle is unsafe.

The expected-node roster is a first-class control-plane input. It is not inferred from whichever nodes happen to report in. An absent node is a missing inventory entry, not proof that the node does not exist. `keel-runtime-control::RuntimeFleetManager` is the privileged application facade for expected-node declaration, enrollment, drain, quarantine, retirement and reviewed inventory sealing; transport handlers must authenticate and authorize each caller before invoking it.

## 2. Authority and identity model

A fleet member is keyed by `(authority_key, node_id)`. `node_id` is stable across process restarts. `node_incarnation_id` identifies one process lifetime and must change when a new process takes over the stable node identity.

A member record contains:

- membership state and per-node monotonic `membership_epoch`;
- process incarnation;
- serving protocol version;
- SHA-256 digest of the node's capability profile;
- a bounded failure code when quarantined.

The fleet head contains the global membership epoch, protocol floor, current roster digest, inventory-completeness bit and sticky legacy-bridge seal.

`fleet_inventory_sha256` hashes the sorted stable node IDs only. Status, incarnation, protocol and per-node epoch are deliberately excluded: ordinary state transitions and process restarts must not change which machines are in the expected fleet. Duplicate node IDs and mixed authority keys are rejected.

## 3. Membership state machine

Allowed transitions are enforced in the shared contract and again in the DB adapters:

| Current | Next | Meaning |
|---|---|---|
| absent | Expected | Operator declares a stable node identity |
| Expected | Enrolled | KF19 process proves its incarnation, protocol and capability digest |
| Expected | Retired / Quarantined | Explicit removal or failed trust check |
| Enrolled | Serving | Only after KF18 has exact durable Serving evidence and a live admission lease |
| Enrolled | Draining / Retired / Quarantined | Safe stop or quarantine |
| Serving | Draining / Quarantined | Stop renewal or isolate a failing node |
| Draining | Drained / Quarantined | Lease is absent/expired and local ingress is blocked |
| Drained | Enrolled / Retired / Quarantined | Explicit re-enrollment, normally with a new process incarnation |
| Quarantined | Retired | Terminal resolution |
| Retired | — | Terminal |

Every transition compares the expected per-node epoch, advances the per-node and fleet epochs, updates the projection and appends an immutable event in one database transaction. Reusing an operation ID with a different payload is rejected. Drain transitions preserve the enrolled protocol/capability evidence. A process-incarnation change is legal only from Drained to Enrolled.

The reconciler does not auto-enroll a Drained node. An operator or trusted enrollment controller must explicitly create the `Drained -> Enrolled` transition.

## 4. Legacy bridge retirement

The old process-local `ServingBridge` is now compiled only with the opt-in `legacy-serving-bridge` feature. The normal `serving-bridge` feature exposes KF18 distributed reconciliation without exposing the local legacy bridge. `serving-bridge-http` implies the legacy feature because its tests specifically exercise the retired path.

`seal_legacy_bridge` locks the fleet head and verifies the exact current roster digest and membership epoch. The initial seal requires every expected member to be either:

- `Serving`, with exact KF18 serving-node evidence and a live DB-clock lease; or
- `Retired`, with no live lease.

The seal is sticky and an append-only `legacy_bridge_sealed` event is recorded. It cannot be removed by an ordinary membership transition or database API call.

A subsequent roster change invalidates `inventory_complete`. On a sealed fleet this immediately blocks new lease acquisition and renewal. The new roster can be re-attested through `inventory_attested` only after the changed member is enrolled or drained and all existing serving members still have exact live KF18 evidence. The legacy bridge is not re-enabled by re-attestation.

**Important boundary:** a database cannot independently discover an unregistered legacy process. The initial roster must be reconciled against infrastructure inventory, deployment/orchestrator state, network endpoints, and host ownership records. The seal proves consistency of the declared roster and KF18 evidence; it does not prove that the operator's source inventory omitted no machine.

## 5. Admission and cutover invariants

For every KF19 serving admission (before and after the legacy seal):

1. PostgreSQL and MySQL acquire/renew paths lock-read the KF17 head, KF18 serving evidence, and KF19 fleet head/member in the shared lock order used by cutover.
2. The member projection must match a contiguous immutable per-node event history; the preflight eligibility read also validates that history and the recomputed roster digest.
3. Acquisition requires `Enrolled` or `Serving`; renewal requires `Serving`, for the exact process incarnation and protocol floor.
4. If the sticky seal exists but the roster digest is stale, admission fails closed until re-attestation.
5. KF18 local ingress remains bounded by the DB-clock lease translated into a conservative local deadline.
6. A node cannot become `Serving` in the fleet ledger before the KF18 serving-node projection and live admission lease exist.
7. Quarantine denies future acquire/renew operations but deliberately preserves an outstanding DB lease expiry. The conservative local KF18 deadline precedes that expiry, so a later retirement/cutover cannot erase the remaining local serving window.
8. A KF17 activation commit locks the fleet head. It requires a complete roster and no `Serving`, `Draining`, `Expected` or `Quarantined` members. `Enrolled`, `Drained` and `Retired` are allowed at this cutover boundary; enrolled nodes can reconcile to the newly committed target after the commit.
9. KF17's pre-existing incumbent lease barrier remains active independently of the fleet-state barrier.

Membership transitions and KF17 commit serialize on the fleet head row. Lease acquire/renew reads it with a shared lock. A successful update cannot be followed by an admission decision based on the prior roster state within the same transaction ordering.

## 6. Persistence and adapter parity

PostgreSQL uses platform-only RLS (`kelson_platform`) and immutable-event triggers. MySQL uses InnoDB transactional tables and immutable-event triggers; its effective authorization boundary is the restricted database account/privilege set and service deployment configuration. Both adapters:

- validate state transitions in the contract layer;
- lock the fleet head before a membership write;
- enforce event/idempotency uniqueness;
- compare the member projection with a contiguous immutable event history;
- compute the roster digest from persisted records;
- record seal/re-attestation events;
- verify KF18 node evidence and DB-clock lease state at state boundaries.

The migration has paired up/down files and single-file mirrors for both dialects. The migration registry names KF17, KF18 and KF19 in order.

## 7. Failure behaviour

| Failure | Required behaviour |
|---|---|
| Unknown node identity | Reconciliation refuses admission |
| Wrong process incarnation | Reconciliation and DB lease operations refuse admission |
| Drained node restarts | It stays drained until explicit re-enrollment |
| Serving node starts draining | No renewal; ingress blocks locally; release or lease expiry precedes Drained |
| Database acknowledgement lost | Same operation ID/payload is safe to retry; conflicting reuse is rejected |
| Membership event/projection mismatch | Read and reconciliation fail closed |
| Roster changes after seal | Admission and KF17 cutover block until a new inventory attestation |
| Legacy process remains deployed | It is outside KF19 lease enforcement; it must be found and drained by the external rollout procedure |
| Database unavailable | No new lease is inferred; existing traffic is bounded by the local admission deadline |
| Database clock/failover violates declared skew bound | Safety proof is invalid; serving must be disabled until time authority is restored |

## 8. Known qualification boundary

This source increment does not constitute production proof. Rust compilation, `cargo test`, SQLx runtime checks, PostgreSQL/MySQL migration execution, transaction-race testing, and multi-host fault injection must pass in CI or a dedicated qualification environment.

KF18's concrete trusted artifact-signature, signer-revocation, bounded-download/materialization, and generation-pinned readiness adapters remain deployment responsibilities. KF19 does not replace those checks.
