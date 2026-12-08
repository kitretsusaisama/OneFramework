# L18 reconciliation — what exists, what's missing

Date: 2026-12-08. Spec: *L18 — Enterprise Control Plane, Governance, Fleet
Authority & Policy Enforcement*.

This document reconciles the L18 spec against the tree. Every claim here was
checked against code; where the spec and the code disagree, the code wins and
that is recorded as a finding.

**Headline:** L18 is **not** a greenfield layer. `crates/control` already
contains 92 passing tests and the hardest parts — fencing, generations,
reconciliation, approval binding, elevation leases — are built. The gaps are
narrower and more dangerous than "L18 is missing": they are *specific
properties the spec calls out as critical that the code does not yet
guarantee*.

---

## 1. What already exists

| Spec subsystem | Status | Where |
|---|---|---|
| L18-016 Distributed Authority / fencing | **EXISTS** | `crates/control/src/fencing/` — `FencingToken`, `StaleWriterGuard`; conformance in `tests/epoch_fencing_conformance.rs` |
| L18-013 Reconciliation | **EXISTS** | `crates/control/src/fleet/fleet_reconciler.rs`, `generation_convergence.rs` |
| L18-012 Resource identity / generations | **EXISTS** | `kernel::identity::GenerationId`, control generation barriers |
| L18-024/025 Release & deployment governance | **EXISTS (partial)** | `deployment/approval.rs` binds approval to a plan digest; `executor.rs`, `plan.rs` |
| L18-017/018 Fleet & node authority | **EXISTS** | `fleet/node_registry.rs`, `heartbeat_monitor.rs`, `fleet_generation.rs` |
| L18-019 Environment authority | **EXISTS** | `application_registry` `Environment` / `EnvironmentType` |
| L18-002 Organization authority | **EXISTS (in-memory)** | `organization/aggregate.rs` — roles, states, ownership transfer, suspension |
| L18-002/005 Authorization | **EXISTS** | `platform/keel-policies` — `PolicyEngine`, `AccessSnapshot`, ALLOW conjunction |
| L18-006 Delegation | **EXISTS** | `organization` roles + `keel-elevation` leases |
| L18-030 Incident / break-glass | **EXISTS** | `platform/keel-elevation` — `ElevationLease` with independent approver, reason, scope, expiry |
| L18-028 Audit | **EXISTS (partial)** | `platform/keel-integrity` hash chain + `platform/keel-audit` report models |
| L18-029 Attestation | **EXISTS (partial)** | `platform/keel-integrity/src/signature.rs`, `crates/release/trust_root.rs` |
| L18-023 Module governance | **EXISTS** | `crates/control/src/extension/` — registry, revocation, tenant governor |
| L18-033 Tenant governance | **EXISTS** | `platform/keel-tenancy` — records, status, plan limits |
| L18-031/032 Backup & recovery | **EXISTS (partial)** | `control/infrastructure/disaster_recovery.rs`, `activation/durable_recovery.rs` |

## 2. What is genuinely missing

| Spec subsystem | Status | Evidence |
|---|---|---|
| **L18-011 Desired-State Registry** | **MISSING** | No `desired_state` table/type anywhere; `DesiredFleetState` in a reconciler is a *fleet rollout target*, not an authoritative versioned desired-state record with a resource generation. |
| **L18-014 Durable command journal** | **MISSING** | `cli/control_client.rs` dispatches; `grep -r outbox crates/control` returns nothing. §19.3's "record the authorized command + outbox in one transaction" does not exist. |
| **L18-034 Quota Authority** | **MISSING** | `PlanLimits` in `keel-tenancy` is a static plan descriptor, not quota *enforcement at the execution boundary* (§16.2). |
| **L18-036 Federation** | **MISSING** | 4 incidental mentions, no registry, no trust exchange, no revocation propagation. |
| **L18-040 Assurance Engine** | **MISSING** | 5 mentions, all in provisioning text — no independent verification that a claim is true (§18.5). |
| **L18-001 Control API Gateway** | **MISSING** | No control-plane ingress; `cli/` is a client, not a gateway. |
| **L18-003/004 Identity authority as such** | **PARTIAL** | `keel-identity` has principals/memberships/credentials, but no control-plane identity categories (node, controller, module identities) and no propagation-SLO revocation. |
| **Platform-side persistence for control** | **MISSING** | `crates/control` has *no* database dependency. Every aggregate is in-memory. §19's schema domains are unbuilt. |

## 3. Critical findings — where the spec and the code disagree

These are the spec's own "critical weaknesses" (§31) checked against the tree.
Two are real defects, not gaps.

### F1 — The audit chain is unsigned, and a hash chain alone proves little

§13.3: *"A hash chain alone does not guarantee tamper resistance if an attacker
controls the entire storage and signing environment."*

- `keel-integrity` **has** `sign_chain_head` / `verify_chain_head`
  (`hmac.rs`), and the module doc calls them "optional signing of chain segment
  heads".
- **`grep` finds zero callers.** The audit chain is computed and verified, but
  never signed. An attacker with database write access can rewrite a segment and
  recompute its hashes.
- Worse (see F2), the segments are *independent*, so there is no single head to
  sign.

Status: **real gap**. The primitive exists and is unused — the cheapest fix in
the whole L18 programme.

### F2 — Chains are per-`(tenant, day)` segments with no cross-segment link

`platform/keel-integrity/src/chain.rs:29`:

```rust
pub fn chain_id_for(tenant: Option<&str>, day: &str) -> Uuid
```

Every segment begins at `GENESIS_HASH` and hashes only within itself. A deleted
day, a reordered day, or a deleted tenant chain is **undetectable by
`verify_chain`** — there is no head that commits to the previous segment.

This is the structural defect behind §13.3's warning. It is not an
implementation bug in the hash function; it is the *segmentation model*.

### F3 — Fencing is real but process-local; §8.2 requires resource enforcement

§8.2: *"The protected resource must enforce the fencing token. Merely checking
it in the controller process is insufficient."*

`StaleWriterGuard` holds `current_token` in a `struct` (in-memory). It is a
correct *validator*, but nothing persists the current epoch next to the
protected resource, so a process restart resets it and two controllers in one
process could each hold their own guard. The spec's failure scenario (§8.2
steps 1–5) is only prevented if the epoch lives with the data.

Status: **correct primitive, missing authority store**.

### F4 — Approval binding exists and is correct

`crates/control/src/deployment/approval.rs`: `DeploymentApproval` binds to
`approved_plan_digest` and `verify_against_plan` refuses a different plan.
Excellent — §18.2's "approval bound to the exact digest" is satisfied *for
deployments*. It is not yet generalized to releases.

### F5 — No independent approver for control-plane changes

`ElevationLease::validate` refuses `approver == operator` — separation of duties
is enforced for elevation. `DeploymentApproval` does **not** check
`approved_by != requester`; the plan has no requester field to check against.
§12.3's high-risk separation of duties is therefore unproven for deployments.

## 4. Recommended programme

Ordered by *authority correctness per unit of work*, not by the spec's
numbering. Each item is independently shippable.

| # | Work | Why first | Size |
|---|---|---|---|
| **P1** | Sign the audit chain head; persist the signature. Document that a hash chain is tamper-*evident*, not tamper-*proof*. | One primitive, already written, zero callers. Closes F1. | S |
| **P2** | Chain the segments: each segment's genesis becomes `H(previous_segment_head)` instead of the all-zero constant. | Closes F2 — the structural one. Requires a migration for existing rows. | M |
| **P3** | Persist the fencing epoch in the protected resource (`control_authority` table), and make `StaleWriterGuard` read/verify it in the same transaction as the write. | Closes F3; without it the spec's central safety claim is false. | M |
| **P4** | Durable command journal: `(command, idempotency, outbox)` accepted in one transaction. Reuse `crates/adapters` outbox, not a second one. | §19.3; the foundation the rest needs. | M–L |
| **P5** | Desired-state registry with `(resource, generation)` and history; reconcilers read it instead of ad-hoc structs. | §7.1; the thing that turns "commands" into "reconciliation". | L |
| **P6** | Separation of duties on `DeploymentApproval` (add requester, refuse self-approval). | Small, closes F5. | S |
| **P7** | Quota enforcement at the execution boundary, reusing `PlanLimits`. | §16.2. | M |

**Deferred, with reasons:**

- **L18-001 Gateway** — there is no serving host to put it in front of; same
  blocker as the L15/L16 serving-stack host.
- **L18-036 Federation** — needs P5 (desired state) and P4 (durable commands)
  to have anything to federate.
- **L18-040 Assurance Engine** — by definition must be built *after* the claims
  it verifies exist. Building it now verifies nothing.
- **Full §19 schema** — derive from P4/P5, not from the spec's table sketch.

## 5. The honest position

The spec reads like a greenfield enterprise control plane. The tree contains a
control plane that is roughly **half-built at the policy/inventory level and
thin at the durability level**: it can reason about authority and reconciliation,
but it cannot yet *persist* an authorized command, cannot sign its audit chain,
and enforces fencing in the wrong layer.

The single most valuable thing in this reconciliation is F1: a security
primitive that exists, is correct, is documented as important, and is never
called. That is cheaper to fix than anything else in L18 and it closes the
spec's most-repeated critical weakness.
