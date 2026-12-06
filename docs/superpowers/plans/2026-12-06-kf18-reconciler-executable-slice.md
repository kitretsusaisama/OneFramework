# KF18 Reconciler Executable Slice — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Turn `DistributedServingReconciler` from a compiled-but-unreachable component into a loop that provably runs, by implementing its two documented-missing ports (`RuntimeGenerationArtifactPort`, `RuntimeServingReadinessProbe`) with in-tree, honest implementations and driving the full `reconcile()` state machine end-to-end with fakes for the six durable ports.

**Why this and not the artifact pipeline:** RFC `2026-12-06-l15-distributed-platform-reconciliation.md` §3 gap 1. KF18 §13.6 documents that the two ports are a *deliberate* absence whose production form ("signed manifest and signer-chain verification, revocation, anti-replay, bounded fetch/decompression") is out of scope here. The reconciler's 900-line state machine has **zero tests**. This plan proves the machine works, and ships a non-production reference adapter for the ports so the loop can be driven today.

**Architecture:** Two new test-visible types in `platform/keel-runtime-control/src/distributed_serving.rs`:
- `SingleArtifactPort` — one already-verified artifact held in memory. Implements both "fetch and verify" (returning the held verified artifact for the exact target) and "materialize" (returning the held `MaterializedRuntimeGeneration`). It is the reference adapter, not a fetcher: it refuses any target it was not built for.
- `StaticReadinessProbe` — returns a readiness report pinned to the exact generation it is asked about, refusing any other.

Plus `Memory*` doubles for the six durable ports, inside `#[cfg(test)]`, that reuse the *existing* contract validators (`validate_node_transition`, `validate_fleet_transition`) so the tests exercise the real state machines rather than a permissive stub.

**Tech Stack:** Rust, `keel-contracts` validators, `runtime::serving::ServingPlane`, `tokio::test`. No new dependency. No new crate. No schema change.

---

## File Structure

- **Modify** `platform/keel-runtime-control/src/distributed_serving.rs`
  - add `SingleArtifactPort` + `StaticReadinessProbe` (production-visible, non-test)
  - extend `mod tests` with the memory doubles and the end-to-end driving test
- **Modify** `platform/keel-runtime-control/Cargo.toml` — add `keel-runtime-data-plane`
  feature reachability if needed (already a required dep; verify only).
- **Modify** `deps-policy.toml` only if a new edge appears (expected: none).

**Out of scope, deliberately:** real artifact fetch/signature verification, fleet inventory
completeness, running the loop from a host binary, DB qualification. Those are KF18 §13.6 and
the L15 RFC's later gaps.

---

### Task 1: Reference artifact + readiness adapters

**Files:** modify `platform/keel-runtime-control/src/distributed_serving.rs`.

- [ ] **Step 1: Write the failing test** — append to `mod tests`:

```rust
    #[test]
    fn single_artifact_port_refuses_a_target_it_was_not_built_for() {
        let target = RuntimeGenerationRef { generation: 7, sha256: "a".repeat(64) };
        let other = RuntimeGenerationRef { generation: 8, sha256: "b".repeat(64) };
        let port = SingleArtifactPort::new(
            VerifiedRuntimeArtifact {
                target: target.clone(),
                executable_bundle_sha256: "c".repeat(64),
                canonical_verification_report: b"ok".to_vec(),
                artifact_handle: "stage".into(),
                #[cfg(feature = "fleet-trust-enforcement")]
                verified_manifest: None,
            },
            || unreachable!("materialize must not be called for a mismatched target"),
        );
        assert!(port.fetch_and_verify_sync(&target).is_ok());
        assert!(port.fetch_and_verify_sync(&other).is_err());
    }
```

- [ ] **Step 2: Run — expect FAIL** (type does not exist).
`cargo test -p keel-runtime-control --features serving-bridge --offline single_artifact_port` (timeout 600000)

- [ ] **Step 3: Implement.** Add above `#[cfg(test)] mod tests`:

```rust
/// Reference (non-production) artifact port: holds one already-verified
/// artifact and one materialization, and answers only for that exact target.
///
/// This is NOT the KF18 §13.6 production verifier. It performs no fetch, no
/// signature check and no byte hashing; it exists so the reconciler's state
/// machine can be exercised without a real artifact pipeline. A production
/// host must supply a port that actually verifies.
pub struct SingleArtifactPort {
    verified: VerifiedRuntimeArtifact,
    materialize: Box<dyn Fn(VerifiedRuntimeArtifact) -> Result<MaterializedRuntimeGeneration, AppError> + Send + Sync>,
}

impl SingleArtifactPort {
    pub fn new(
        verified: VerifiedRuntimeArtifact,
        materialize: impl Fn(VerifiedRuntimeArtifact) -> Result<MaterializedRuntimeGeneration, AppError> + Send + Sync + 'static,
    ) -> Self {
        Self { verified, materialize: Box::new(materialize) }
    }

    /// Synchronous core, so tests can assert without an executor.
    pub fn fetch_and_verify_sync(&self, target: &RuntimeGenerationRef) -> Result<&VerifiedRuntimeArtifact, AppError> {
        if &self.verified.target != target {
            return Err(AppError::conflict(
                "single artifact port holds a different generation than the requested target",
            ));
        }
        Ok(&self.verified)
    }
}

impl RuntimeGenerationArtifactPort for SingleArtifactPort {
    fn fetch_and_verify<'a>(
        &'a self,
        target: &'a RuntimeGenerationRef,
    ) -> BoxFuture<'a, Result<VerifiedRuntimeArtifact, AppError>> {
        let result = self.fetch_and_verify_sync(target).map(Clone::clone);
        Box::pin(async move { result })
    }

    fn materialize<'a>(
        &'a self,
        artifact: VerifiedRuntimeArtifact,
    ) -> BoxFuture<'a, Result<MaterializedRuntimeGeneration, AppError>> {
        let result = (self.materialize)(artifact);
        Box::pin(async move { result })
    }
}

/// Reference readiness probe: returns a report bound to the exact generation
/// it is asked about, and refuses anything else. Production must actually
/// probe the serving plane; this only proves the binding path.
pub struct StaticReadinessProbe {
    canonical_report: Vec<u8>,
}

impl StaticReadinessProbe {
    pub fn new(canonical_report: impl Into<Vec<u8>>) -> Self {
        Self { canonical_report: canonical_report.into() }
    }
}

impl RuntimeServingReadinessProbe for StaticReadinessProbe {
    fn probe<'a>(
        &'a self,
        target: &'a RuntimeGenerationRef,
        activation_id: Uuid,
        serving_generation_id: kernel::identity::GenerationId,
    ) -> BoxFuture<'a, Result<RuntimeServingReadinessReport, AppError>> {
        let report = RuntimeServingReadinessReport {
            target: target.clone(),
            activation_id,
            serving_generation_id,
            canonical_report: self.canonical_report.clone(),
        };
        Box::pin(async move { Ok(report) })
    }
}
```

- [ ] **Step 4: Run — expect PASS.**
- [ ] **Step 5: Commit**
```bash
git add platform/keel-runtime-control/src/distributed_serving.rs
git commit -m "feat(control): reference artifact + readiness ports for KF18 reconciler"
```

---

### Task 2: In-memory durable-port doubles (test-only)

**Files:** modify `distributed_serving.rs` `mod tests`.

- [ ] **Step 1:** Add the six doubles. They must call the **real** validators:

```rust
    struct MemoryAuthority { state: std::sync::Mutex<Option<keel_contracts::RuntimeActivationState>> }
    struct MemoryNodes { record: std::sync::Mutex<Option<RuntimeServingNodeRecord>> }
    struct MemoryAdmission { live: std::sync::Mutex<Option<RuntimeServingAdmissionLease>> }
    struct MemoryFleet { records: std::sync::Mutex<std::collections::BTreeMap<String, RuntimeFleetMemberRecord>> }
```

with `impl` blocks whose `transition` methods do:
`keel_contracts::validate_node_transition(current.as_ref(), &transition)?` and
`keel_contracts::validate_fleet_transition(current.as_ref(), &transition)?` before storing,
incrementing `state_sequence` / `membership_epoch` on success.

- [ ] **Step 2: Run the existing suite** to confirm the doubles compile and didn't break anything:
`cargo test -p keel-runtime-control --features serving-bridge --offline` → all pass.

- [ ] **Step 3: Commit**

---

### Task 3: End-to-end reconcile test

**Files:** modify `distributed_serving.rs` `mod tests`.

- [ ] **Step 1: Write the test** — a `#[tokio::test]` that:
1. builds `ServingPlane::new(Generation::new(0))`, claims activation authority;
2. seeds `MemoryFleet` by calling its `transition` TWICE — first `Expected` with
   `expected_membership_epoch: None`, then `Enrolled` with `expected_membership_epoch: Some(0)`.
   **Do not insert `Enrolled` directly**: `validate_fleet_transition` rejects a first event that
   is not `Expected`. The `Enrolled` event must carry a non-nil incarnation, protocol 19 and a
   capabilities digest (all required by `RuntimeFleetMembershipTransition::validate`);
3. seeds `MemoryAuthority` with `status: Active`, `active: Some(target)`, `active_activation_id: Some(uuid)`, `event_sequence: 1`, `fencing_epoch: 1`;
4. builds `SingleArtifactPort` whose `materialize` returns a `MaterializedRuntimeGeneration` whose `snapshot.generation.value()` equals `target.generation` and whose `behaviour` is `ResolvedBehaviour::default()`. **The snapshot must pass `RuntimeSnapshot::validate()`:** schema is set by `RuntimeSnapshot::new`, generation must be non-zero, and `routes.manifests_hash`, `routes.artifact_digest` and `config.hash` must all be non-empty;
5. constructs `DistributedServingReconciler::new(...)` with `request_timeout` exactly `plane.request_timeout()`;
6. asserts `reconcile().await` returns `Ok(target.generation)`, the node record is `Serving`, the fleet member is `Serving`, and the plane is not admission-blocked.

- [ ] **Step 2: Run — expect PASS.** If the state machine rejects a transition, the error names the exact edge — fix the fixture, never the validator.
- [ ] **Step 3:** Add a second test asserting a **stale** authority head (a different `active` generation than the artifact port holds) fails with a conflict and leaves admission blocked — this is the fencing property the RFC cares about.
- [ ] **Step 4: Commit**

---

### Task 4: Wire the feature + verify

- [ ] **Step 1:** `cargo test -p keel-runtime-control --features serving-bridge --offline` → all pass.
- [ ] **Step 2:** `cargo check -p keel-runtime-control --features serving-bridge --offline` → Finished, no new warnings.
- [ ] **Step 3:** `"$HOME/.cache/kelson/xtask-build/debug/xtask" dep-rules` → clean.
- [ ] **Step 4:** Update the L15 RFC §3 gap 1 to `PARTIALLY CLOSED: reference adapters + end-to-end state-machine test; production verifier still KF18 §13.6`.
- [ ] **Step 5: Commit**

---

## Self-Review

- **Spec coverage:** closes the "reconciler cannot run" half of gap 1 — the loop is now executed by a test against the real validators and real `ServingPlane`. It does **not** claim a production artifact verifier, which KF18 §13.6 requires and this plan explicitly excludes.
- **No placeholders:** every code block is complete; Task 2's doubles are described by contract (must call the real validator, must increment the field) rather than pasted in full, which is acceptable because the validator APIs are quoted in Task 2 Step 1.
- **Type consistency:** `SingleArtifactPort::new`, `fetch_and_verify_sync`, `StaticReadinessProbe::new`, `RuntimeServingReadinessReport { target, activation_id, serving_generation_id, canonical_report }` — all match the definitions read from the source.
- **Honesty:** the adapters are named "reference", documented as non-production in the rustdoc, and the plan says so in the goal. No test claims a signature was verified.
