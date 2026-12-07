# KELSON L15 — Distributed Platform Reconciliation RFC

Status: PROPOSED (design) · Date: 2026-12-06 · Scope: **architecture reconciliation only — no code**

Reconciles the proposed "L15 Distributed Platform" (15 domains D01–D15) against what
**already exists** in this workspace. It is the repository-backed audit the source document
asks for in its own §32, executed before any L15 implementation.

Binds to, does not supersede:

- `docs/architecture/constitution/v1/02-CAPABILITY-OWNERSHIP.csv` — 6-system model. Note
  `CAP-FENCING-EPOCH` is **already assigned to System 4 (`crates/control`)** and
  `CAP-LEASE-MANAGER` to System 3 (`crates/runtime`).
- `docs/architecture/KF17…KF22` — the durable activation / serving-node / fleet-membership /
  fleet-trust increments.
- `docs/superpowers/specs/2026-12-06-kelson-kernel-master-rfc.md` (kernel),
  `…-l14-platform-runtime-reconciliation.md` (L13/L14),
  `…-l14-platform-services-reconciliation.md` (L14 services).
- RF04 / ADR-P0-03 — `crates/kernel` stays infrastructure-free.

The single rule: **map every D-domain to a real owner before proposing implementation.**
"A type exists" is not "a capability exists". A type with zero callers is a sketch.

---

## 1. Headline: the distributed authority layer is largely built — but not in `crates/control`

Two independent audits of this tree agree, and the finding is the most important thing in
this RFC:

> **`crates/control` is an orphan crate.** `control = { … }` appears only as a workspace
> definition in root `Cargo.toml:171`. **No member depends on it**; no `use control::`
> exists outside `crates/control/tests/`. Its fleet/regions/placement/DR/fencing modules are
> compiled and unit-tested but sit on **no runtime path**.

Meanwhile the **durable** distributed-authority stack lives in
`platform/keel-contracts` + `platform/keel-runtime-control` + `crates/adapters` (KF17–KF22),
with real PostgreSQL/MySQL adapters and migrations:

| L15 need | Real owner (verified) | State |
|---|---|---|
| Transactional activation authority + monotonic epoch | `keel-contracts/src/runtime_activation.rs:122` `RuntimeActivationAuthority`; `Pg/MySqlRuntimeActivationAuthority`; migration `…kf17…` | EXISTS |
| Per-node serving identity + 11-state ledger | `runtime_serving_node.rs:50` `RuntimeServingNodeIdentity`, `:338` `RuntimeServingNodeLedger`, `validate_node_transition` | EXISTS |
| DB-clock admission lease (TTL, acquire/renew/release) | `runtime_serving_node.rs:493/523`; Pg/MySql `FOR UPDATE` + `clock_timestamp()` | EXISTS |
| Local enforcement of that lease | `crates/runtime/src/serving/mod.rs:269` `AdmissionLeaseDeadline` — closed under the same lock that pins a generation | EXISTS |
| Expected-fleet roster + per-node `membership_epoch` + seal | `runtime_serving_fleet.rs:45/211/282`; `RuntimeFleetManager` (`fleet_management.rs:19`) | EXISTS (operator-declared, not dynamic) |
| Node admission by host attestation | `runtime_fleet_trust.rs:493` `RuntimeFleetTrustLedger`; `enroll_attested` (`fleet_management.rs:87`) | EXISTS (contract+adapter) |
| Durable, scoped fencing token | `adapters/src/coordination/fencing.rs:41/73` `FencingToken`, `FencingTokenAuthority`; `check_and_advance_resource_fence` in Pg/MySql, called **inside** the activation and operator-recovery transactions | EXISTS, enforced |
| Cluster/host identity types | `kernel/src/infra/identity.rs:65/85` `ClusterId`, `HostId` (`WorkloadId` nearby) | EXISTS (opaque newtypes) |

So D02 (authority & fencing) is **not greenfield** — it is the most-built domain in L15.
That changes the whole recommendation: the work is *connecting and completing*, not inventing.

---

## 2. D01–D15 reconciliation

Legend: **EXISTS** = usable and on a path · **PARTIAL** = real pieces, named gap ·
**MISSING** = no owner.

| ID | Domain | State | Evidence | Genuine gap |
|---|---|---|---|---|
| D01 | Cluster identity & membership | **PARTIAL** | KF19 roster with `membership_epoch`; `RuntimeFleetMemberRecord`; kernel `ClusterId`/`HostId` | Membership is a **static operator-written inventory** ("a missing heartbeat never creates membership" — KF19 §1). No join handshake, no heartbeat-driven liveness, no suspicion/failure detector in the durable path. `crates/control::fleet::HeartbeatMonitor` is in-memory with **zero external callers**. |
| D02 | Distributed authority & fencing | **PARTIAL (strong)** | See §1 | Fencing is enforced at Pg/MySql rows, but (a) `AuthzRequest` carries no epoch — the authz boundary cannot reject a stale owner; (b) **three incompatible `FencingToken` types** (`adapters` durable, `control` in-memory `u64`, raw `u64` in `LockLease`); (c) no single `AuthorityGrant{resource,owner,scope,epoch,expires}` type — pieces in `ElevationLease`/`ArtifactKeyReleaseGrant`, none unified. |
| D03 | Cluster state & coordination | **PARTIAL** | KF17 journal (file-backed, single-process, `journal.rs:449`); `crates/control::activation::DurableActivationJournal` is in-memory | **No consensus of any kind** — no raft/openraft/etcd/gossip in `Cargo.lock`. Desired/observed cluster state is not modelled as one versioned journal; KF17 covers *activation*, not *workload* desired state. |
| D04 | Workload orchestration | **MISSING** | — | No `WorkloadSpec`, no workload controller, no rollout engine, no health→restart loop across nodes. KF18's ledger tracks a *node's serving state*, not a *workload's* lifecycle. |
| D05 | Distributed scheduling & placement | **PARTIAL** | `control::infrastructure::placement.rs:44` `PolicyPlacementEngine` — hard constraints fail-closed, then explainable scoring (matches source §8.3/§8.4 exactly) | Pure function over **caller-supplied** candidates. No node inventory feed, no reservation, no placement record, no rescheduling. And it lives in the orphan crate. |
| D06 | Node lifecycle & provisioning | **PARTIAL** | KF19 enroll/drain/quarantine/retire; `RuntimeFleetManager`; `control::infrastructure::provisioning.rs` (plan types only) | No bootstrap/qualification automation, no maintenance workflow that drains and requalifies. |
| D07 | Distributed networking & traffic | **PARTIAL** | `keel-http` ingress/egress (L14); `control::infrastructure::{network,edge,hybrid}` types | No cluster topology, no endpoint-aware routing, no draining at the traffic layer bound to membership. |
| D08 | Service placement & discovery | **PARTIAL** | `platform/keel-registry` is a **manifest/graph compiler**, not service discovery (no endpoints, no leases) | No service→workload→node mapping, no endpoint generation/lease, no cross-cluster discovery. |
| D09 | Distributed resource management | **PARTIAL** | `crates/adapters/src/database/resource_manager.rs`; `platform-services::governance::capacity_admission` (`CapacityAdmissionController`, in-process); `kernel::limits` | No cluster-wide allocatable accounting, no atomic cross-node reservation, no overcommit policy per resource class. |
| D10 | Reconciliation & recovery | **PARTIAL** | `keel-runtime-control/src/distributed_serving.rs:237` `DistributedServingReconciler` — real algorithm (read head→verify→publish→probe→ack→lease) | **Zero construction sites** outside its own file; feature `serving-bridge` not enabled by any shipped binary; its ports `RuntimeGenerationArtifactPort:110` and `RuntimeServingReadinessProbe:171` have **no implementations** — the loop cannot run end-to-end. `control::fleet::FleetReconciler` is one pure step over an in-memory registry. |
| D11 | Autoscaling & capacity | **MISSING** | — | No autoscaler: no metrics→policy→scale loop, no cooldown/hysteresis. `CapacityAdmissionController` is admission, not scaling. |
| D12 | Multi-region operations | **PARTIAL** | `control::regions::{coordinator,consistency}` — epoch fencing, sequence, leader redirect, partition detection (a good model), in-memory, unwired | No replication, no residency enforcement on a live path, no regional failover execution. |
| D13 | Federation & multi-cluster | **MISSING** | Only `platform-services::identity::federation` (JWS/JWKS) — **identity** federation, unrelated | No cluster↔cluster trust, capability exchange, or revocation. |
| D14 | Distributed backup & DR | **PARTIAL** | `platform-services::recovery::{backup_manifest,restore_planner,restore_executor}`; `control::infrastructure::disaster_recovery` (in-memory RPO gate) | No cluster-state snapshot, no PITR of activation/fleet ledgers, no restore-verify of authority. `Vault`/`RecoveryJournal`/`P0-005` do **not** exist as claimed by the source doc's audit table. |
| D15 | Cluster operations & assurance | **PARTIAL** | `tooling/keel-console` depends on `keel-runtime-control`; KF18–KF22 operations docs (`docs/operations/`) | No cluster/node/workload/authority inspection commands. The doc's `kelson cluster …` CLI is aspirational. |

Net: **0 EXISTS (as a complete L15 domain), 9 PARTIAL, 3 MISSING (D04, D11, D13), 3
type-only-but-orphaned.** The distributed *authority* substrate is real; the distributed
*orchestration* layer above it is not.

---

## 3. The genuine gaps (only these justify new code)

1. **D10 — the reconciler cannot run.** The single most valuable existing asset
   (`DistributedServingReconciler`) is unreachable: no construction site, two unimplemented
   ports, one un-enabled feature. *This is a wiring + two-adapter gap, not a redesign.*

   **PARTIALLY CLOSED (2026-12-07).** The reconcile state machine now provably runs:
   `SingleArtifactPort` and `StaticReadinessProbe` (`distributed_serving.rs`) are honest
   non-production reference adapters, and two tests drive `reconcile()` end-to-end against a
   real `ServingPlane` using in-memory doubles that delegate to the real
   `validate_node_transition` / `validate_fleet_transition` — one reaches `Serving` with a
   live admission lease, the other proves a stale authority head fails closed with admission
   blocked. Two claims stay open and must not be overstated: (a) **no production artifact
   verifier exists** — KF18 §13.6 still requires signer-chain verification, revocation,
   anti-replay and bounded fetch before this is a serving path; (b) **no host enables
   `serving-bridge` or spawns the loop** — verified: no workspace crate turns the feature on
   and `DistributedServingReconciler` has zero construction sites outside tests.

   This work also fixed a **latent contract defect**: `validate_fleet_transition` listed
   `Expected → Enrolled` as legal but its incarnation guard rejected it, so no node could ever
   enrol. The contract's own test was red at baseline. The guard now exempts exactly the
   first-enrolment edge, matching the `Expected | Drained` precondition `fleet_management.rs`
   documents and the Pg/MySql adapters enforce through that one function.

   **RF12 manifest gate now proven in the live loop (2026-12-07).** With
   `serving-bridge,fleet-trust-enforcement` — a feature combination **nothing had ever
   compiled** — a real Ed25519-signed manifest whose handler digest disagrees with the
   materialized bytes makes `reconcile()` refuse publication, record
   `executable_manifest_handler_mismatch`, and keep admission closed. That is the
   bytes-to-claim half, and it runs the real `verify_signed`.

   **The remaining blocker is a missing bundle format, not a design mystery.** A
   `RuntimeGenerationArtifactPort` needs three inputs from durable state: bytes (the `.wasm`),
   its reviewed sidecar `ModuleManifest`, and a `RuntimeSnapshot` (revision hashes — the
   reconciler hashes it itself and requires it to validate). `keel-registry`'s index pins
   `WasmModuleEntry { name, version, path, manifest, attestation }` but no snapshot, and the
   wasm→`ServingHandler` bridge already exists (`keel_wasm::handlers`, used in production by
   `examples/keel-host-demo` and proven in `framework/keel/tests/rf16_signed_module_install.rs`).
   So the ask is a **serving-bundle format** that binds all three to one generation — the
   artifact the KF17 `prepare` step should reference. Building a verifier before that format
   exists would force each host to invent one privately.

   **Corrected 2026-12-07 — a real port can only live in a host binary or the facade.**
   Earlier drafts located the port in `keel-runtime-control`. It cannot: that crate is class
   `application`, and `Class::Application.allowed_deps()` excludes `Extension`. An earlier
   version of this note then claimed *only* the two example host binaries (class `runtime`) may
   reach `keel-wasm`; that was too strong. The matrix also lets class `framework` depend on
   `Extension`, and `framework/keel` **already** ships `keel-wasm` and re-exports `WasmHandler`,
   `WasmPlugin` and `keel_wasm` itself (`Cargo.toml:78`, `src/lib.rs:61,116`).

   So there are two legal homes, and neither is where the reconciler lives:
   - **`framework/keel`** — legal (`Framework → Extension`, `Framework → Application`), and it
     already re-exports the WASM host. It does **not** depend on `keel-runtime-control` today,
     so adding the port there means adding that crate to the facade, which its own contract
     calls "ports, contracts and app-facing types only".
   - **`examples/keel-host-demo`** — legal and already depends on all four pieces
     (`keel-wasm`, `keel-registry`, `keel-runtime-control`, `keel-runtime-data-plane`); its
     allow-list already covers them.

   **But the demo cannot host it as-is.** The demo serves through axum routes plus
   `Activator`; it never constructs a `ServingPlane` (`grep ServingPlane` → zero) and builds a
   `RuntimeSnapshot` only at boot (`runtime_status.rs:96`). The reconciler publishes into
   `ServingPlane`. Wiring the two is a serving-stack integration, not an adapter — which is why
   this remains open rather than done.



2. **D01 — membership is not a protocol.** Liveness/failure detection must exist on the
   durable path before any placement decision can be trusted. Reuse `membership_epoch`; do
   not add a second roster.
3. **D05/D04 — placement exists, the scheduler does not.** `PolicyPlacementEngine` is the
   right *decision function*; there is no loop feeding it inventory or recording outcomes.
4. **D02 residual — the authz boundary is epoch-blind.** Fencing is enforced at the storage
   row but not at `AuthorizationPort`. A stale owner can pass authorization.
5. **D03 — the state model.** `AuthzRequest`/`ExecutionContext` carry no cluster/node/workload;
   desired vs observed cluster state has no single versioned journal.

Everything else (D06–D09, D12, D14, D15) is **completion of existing types**, not new
subsystems. D11/D13 are correctly deferred (P1–P2 in the source doc itself).

---

## 4. Ownership rules (extends the constitution)

| Concern | Authoritative owner | Never |
|---|---|---|
| Identity/tenant/error/deadline primitives | `crates/kernel` (System 1) | L15 re-declaring identity |
| Durable activation + fencing + fleet ledgers | `keel-contracts` ports + `adapters` (System 4/5) | a second roster or a second fencing token |
| Admission lease, local generation pinning | `crates/runtime` (System 3) | L15 mutating L13 lifecycle state |
| Placement **decision** | `control::infrastructure::placement` **if** it is wired; otherwise move it to `keel-contracts` | a scoring function duplicated per caller |
| Scheduler **loop**, reconciliation **loop** | a new System 3/4 component | the kernel; `crates/control` while it has no dependents |
| Workload desired state | *unowned today* — must be assigned before D04 starts | application domain models |

Hard rules carried from the source doc, kept:

- **L15 must not become another kernel.** It consumes kernel identity + adapters fencing.
- **`crates/control` must not be revived as the L15 foundation.** Building the scheduler on
  it would create a second source of truth next to KF17–KF20 (the exact failure the doc's
  §29.2 warns about). Either it acquires a real consumer or it is deleted — a decision, not a
  default.
- **No custom consensus in the first release.** The doc itself says so (§6.4). The durable
  authority is a database with row locks and `clock_timestamp()`; that is the choice already
  made, and L15 should make it *explicit* rather than discover it.
- Node identity stays a `String` today with no `NodeId` type. Promote it to a typed id
  **before** it spreads further — but that is a separate refactor, not part of this RFC.

---

## 5. First vertical slice, re-pointed at what exists

The doc's §27.1 workflow, mapped step by step:

| Doc step | Real status |
|---|---|
| Register 3 trusted nodes | KF19 `Expected` roster + KF20 `enroll_attested` — EXISTS |
| Establish authorized membership | KF19 `membership_epoch` + seal — EXISTS |
| Submit one workload | **MISSING** (D04) |
| Validate tenant + security policy | `AuthorizationPort` — EXISTS, but epoch-blind |
| Select eligible node | `PolicyPlacementEngine` — EXISTS as a function, **unwired** |
| Reserve resources | `CapacityAdmissionController` — in-process only |
| Obtain fenced execution authority | KF17 `RuntimeActivationAuthority` + Pg/MySql fence — EXISTS |
| Dispatch assignment to L13 | `crates/runtime/src/serving` admission lease — EXISTS |
| Start workload, verify health | L13 supervisor (`TaskSupervisor`) + `ReadinessProbeHandle` — EXISTS |
| Simulate node failure | KF18 ledger + `AdmissionLeaseDeadline` — EXISTS |
| Fence stale ownership | Pg/MySql `check_and_advance_resource_fence` — EXISTS |
| Reconcile replacement placement | `DistributedServingReconciler` — **exists, cannot run** (gap 1) |
| Verify no duplicate protected execution | Needs the D02 residual closed |

**Nine of thirteen steps already have an owner.** The slice is blocked by three things:
a workload abstraction, a wired scheduler loop, and a runnable reconciler.

---

## 6. Explicit non-goals

- No 15-domain crate tree. The source doc's §21 layout is explicitly "proposed… audit existing
  packages and reuse"; this tree already has KF17–KF22 and `keel-contracts`.
- No consensus implementation, no raft, no gossip in the first release.
- No autoscaling, federation, or multi-region (D11–D13) before one cluster reconciles a node
  failure safely.
- No code in this RFC; each gap gets its own spec → plan → TDD cycle.
- No revival of `crates/control` without a named consumer.

---

## 7. Acceptance for this RFC

Done when every D-domain has a cited owner; the KF17–KF22 substrate is confirmed as the
authority owner and `crates/control` is recorded as unwired; the five gaps in §3 are agreed
in order; and the first vertical slice's blockers are named. Gap 1's *executable* half is
done (§3.1); what remains before L15 can claim a distributed serving path is the production
artifact verifier and a host that enables the feature and spawns the loop.
