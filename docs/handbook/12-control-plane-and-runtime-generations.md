# 12. Control plane, runtime generations and no-rebuild model

## 12.1 Why a separate control plane exists

A large EGHIL deployment needs a durable authority that decides which application artifact and runtime generation should be active on which serving nodes. If every serving process can independently decide that a release is active, a rolling update can split the fleet, revive stale code or allow an old host to commit writes after a newer host has taken over.

The control plane records desired state and admission/activation authority. Serving nodes report observed state and execute only under a valid generation, identity, lease and fencing token.

## 12.2 Runtime generation model

A runtime generation is an immutable snapshot of application components/configuration/policy/module state that a request or job pins for its lifetime. New work should enter the active generation after admission. Existing work remains bound to the generation that began it and must be drained or fenced according to policy.

A generation switch should include:

- candidate artifact/release identity and digest;
- application plan/module graph and compatibility result;
- configuration/feature/policy revision;
- trust and evidence references required by the target;
- activation authority and fencing token;
- per-node admission and acknowledgement;
- health/readiness and canary evaluation;
- durable commit and observed-state reconciliation;
- rollback target and recovery record.

Do not mutate a live generation in place. Build and validate a new candidate, then atomically point new requests to the new snapshot only when the activation authority says it is admissible.

## 12.3 Control-plane package roles

- `crates/control`: desired state, activation, application registry, deployment, extensions, fencing, fleet, infrastructure, marketplace, organization, regional control, remediation and rollout concepts.
- `platform/eghil-runtime-control`: candidate validation, activation journal, rollout state, serving bridge, distributed serving, fleet trust and attestation surfaces.
- `platform/eghil-runtime-data-plane`: pinned `RuntimeSnapshot` generation and its execution cell.
- `platform/eghil-deployment`: release channels, install/upgrade/uninstall, promotion/rollback and TUF-related concepts.
- `crates/release`: release manifest, signature/provenance, trust roots, SBOM and compatibility.

These packages overlap intentionally at different abstraction levels, but their canonical ownership and final dependency boundaries are part of KF-01 governance, which is currently blocked. Do not create a second activation authority or bypass the durable runtime-control interfaces.

## 12.4 Activation and fencing flow

```mermaid
sequenceDiagram
  participant CI as CI / release authority
  participant Ctrl as Durable control plane
  participant Node as Serving node
  participant Data as Runtime data plane
  participant Obs as Fleet observer
  CI->>Ctrl: Submit signed candidate + evidence refs
  Ctrl->>Ctrl: Validate candidate, policy and compatibility
  Ctrl->>Ctrl: Commit desired generation + fence
  Ctrl->>Node: Prepare/admit generation
  Node->>Node: Verify manifest, trust, local resources and runtime state
  Node-->>Ctrl: Prepared/ready acknowledgement
  Ctrl->>Node: Activate with current fence
  Node->>Data: Publish immutable generation snapshot
  Data-->>Node: New work pins active snapshot
  Node-->>Obs: Report observed generation/health
  Obs->>Ctrl: Reconcile desired vs observed
  Ctrl-->>CI: Rollout status / rollback decision
```

A successful API response to a deployment command does not prove each node has activated the new generation. Use the durable rollout status and observed fleet evidence.

## 12.5 No-rebuild: what it means

The no-rebuild goal is that a host process can activate a new, verified application/module generation without recompiling or relinking the host binary, while preserving policy and lifecycle invariants. It does **not** mean:

- arbitrary native code can be hot-loaded safely;
- the application can skip build/release signing;
- a module can change its contract without compatibility checks;
- a host can trust any artifact from a mutable URL;
- an in-flight request can be rebound to a different generation;
- schema changes can be applied without migration compatibility;
- the loader can use plaintext fallback when decryption fails.

The safe model is signed/immutable release metadata, content-addressed artifact bytes, manifest and ABI validation, least-privilege module imports, resource budgets, durable activation authority, immutable generation snapshots and rollback/recovery.

## 12.6 KF17–KF22 trust chain

- **KF17:** durable runtime activation authority.
- **KF18:** distributed serving nodes and admission leases.
- **KF19:** fleet membership and legacy-serving retirement.
- **KF20:** production qualification and serving-host trust enforcement.
- **KF21:** provider evidence broker and provenance receipt.
- **KF22:** TPM 2.0 evidence path, quote/event-log/PCR validation and AK enrollment.

Each stage depends on the earlier authority and identity bindings. A provider statement or TPM quote must bind the actual challenge, authority, node, identity epoch, serving key and runtime measurement. The exact verification and limitation notes are in the corresponding `docs/architecture/KF18...KF22...` and `docs/operations/` records.

## 12.7 What must be measured

- Desired and observed generation per node.
- Current activation fence/epoch and lease expiry.
- Nodes admitted, drained, degraded, quarantined or rolled back.
- In-flight request/job counts by generation.
- Preparation/activation time and failure category.
- Candidate digest/signature/provenance and policy compatibility.
- Stale-node and duplicate-generation attempts.
- Rollback duration and whether the prior artifact remains available.

## 12.8 Current integration limits

The presence of generation state and a durable activation authority does not prove every application is dynamically loading modules. The P0 source change wires facade module discovery and graph compilation into `prepare()`, but the Rust tests for that change have not yet run. `your-app` still says its module list is compile-time today. KF23 startup loader and hot activation remain partial/blocked. Treat no-rebuild as an architectural objective whose full chain needs end-to-end proof in the target host, not as a blanket property of every app in this repository.
