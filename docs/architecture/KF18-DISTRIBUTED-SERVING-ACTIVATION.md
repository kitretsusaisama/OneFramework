# KF18 — Distributed Serving Activation

Status: source implementation increment added; **not production-qualified**. See `KF18-IMPLEMENTATION-REPORT.md` and `docs/operations/KF18-SERVING-NODE-INTEGRATION.md` for implementation and deployment limits.
Baseline: `EGHIL_NO_REBUILD_DURABLE_AUTHORITY_INCREMENT.zip` (KF17 durable authority increment).

## 1. Objective

Make the KF17 database authority the sole durable source of desired generation while allowing independent serving hosts to reconcile, apply, attest, and become ready for that exact generation. Local serving pointers are projections only. A node must fail closed whenever it cannot prove that its local executable state corresponds to the committed immutable artifact.

## 2. Verified baseline facts

- `platform/eghil-contracts/src/runtime_activation.rs` defines `RuntimeActivationAuthority` with `read`, `prepare`, `commit`, `reject`, and `abandon_stale` operations.
- PostgreSQL and MySQL adapters implement that authority in `crates/adapters/src/database/{postgres,mysql}/runtime_activation.rs`.
- `platform/eghil-runtime-control/src/serving_bridge.rs` still owns a process-local `Activator`, a process-local `pending` publication slot, and a local `ServingActivation` publisher.
- `ServingBridge::boot` compares local control and serving sequence/derived IDs. It does not read KF17's database authority.
- `ServingBridge::reconcile_pending` reconciles local journal/publication state, not a durable per-node acknowledgement ledger.
- `ServingActivation` is sealed in `crates/runtime/src/serving/port.rs`; this is intentional and should remain sealed.
- `RuntimeGenerationRef.sha256` is documented as the canonical signed generation-manifest digest. The current bridge derives its serving UUID from a `RuntimeSnapshot` hash. These are not interchangeable identities.
- The source package has PostgreSQL/MySQL authority tests, but those tests do not prove multi-host serving convergence.

## 3. Non-negotiable invariants

1. **Authority uniqueness:** one `(authority_key)` has one database-authoritative active generation.
2. **Monotonic fencing:** a node/controller with epoch `e` cannot mutate authority or acknowledge work after a higher epoch has superseded it.
3. **Immutable identity:** `(generation, manifest_sha256)` is the artifact identity. A generation number alone is never sufficient.
4. **CAS activation:** commit succeeds only for the exact prepared activation ID, fencing epoch, and expected active identity.
5. **No local authority:** a local pointer cannot advance the cluster's desired generation.
6. **No false readiness:** publication, process health, and readiness are separate states.
7. **Restart determinism:** after restart, a node reconstructs desired state from the authority and rehydrates the exact artifact; it does not trust process memory.
8. **Stale-node isolation:** stale or partitioned nodes cannot rejoin admission using an old epoch or old acknowledgement.
9. **Fail-closed uncertainty:** ambiguous commit, artifact verification, publication, or acknowledgement outcomes keep ingress blocked until reconciled.
10. **Rollback is forward identity:** rollback to old code is a new monotonically increasing generation with a new manifest identity.

## 4. Required identity boundary

The current code has two distinct identities:

- KF17 artifact identity: canonical signed manifest SHA-256 (`RuntimeGenerationRef.sha256`).
- Serving runtime identity: UUID derived from the runtime snapshot hash (`ServingBridge` / `serving_content_digest`).

KF18 must not compare these as if they were the same digest. Add a verified artifact materialization contract that returns a serving bundle carrying both identities:

- committed `RuntimeGenerationRef`;
- verified manifest digest and signer/key identity;
- content-addressed artifact location;
- materialized runtime snapshot identity;
- executable/module bundle digest(s);
- compatibility/schema/runtime ABI metadata.

The materializer must verify bytes before constructing/publishing the serving generation. The mapping from manifest identity to runtime snapshot and executable bytes must be explicit and auditable. Never accept caller-supplied digest metadata without verifying the bytes.

## 5. Distributed node state machine

Each node has a durable, monotonic reconciliation record keyed by `(authority_key, node_id)` and tied to a specific activation ID and artifact identity.

States:

- `observed`: node read an authoritative committed head.
- `fetching`: exact artifact retrieval started.
- `verified`: signature, manifest, digest, compatibility and policy checks passed.
- `materialized`: executable/runtime bundle built in memory or staged locally, not yet serving.
- `published`: local serving pointer now references exact target identity; admission remains blocked.
- `probing`: generation-bound readiness probes are running.
- `ready`: readiness token matches authority key, activation ID, generation, digest, node incarnation, and fencing epoch.
- `serving`: admission is enabled for the exact ready generation.
- `failed`: deterministic failure; retain evidence and do not serve target.
- `uncertain`: side effect may have happened but acknowledgement was lost; reconcile by reading local and durable state.
- `superseded`: a newer committed activation makes this work obsolete; do not publish/serve stale target.

Allowed progression is monotonic within an activation. A newer authority head supersedes older work. A process restart increments/changes a node-incarnation identity; old readiness tokens cannot be reused by the new process incarnation.

## 6. Proposed reconciliation algorithm

1. Start with ingress blocked. Generate a fresh node-incarnation UUID.
2. Read the authoritative activation head from `RuntimeActivationAuthority`.
3. If empty, follow explicit bootstrap policy; do not infer a generation from local disk.
4. If prepared, do not serve the pending target. Continue serving the previous committed target only if the policy explicitly permits it and local attestation proves it is still the committed active generation. Otherwise remain blocked.
5. If active, persist/refresh the node's observed record with authority event sequence, activation ID, fencing epoch, generation, and manifest digest.
6. Fetch the artifact by immutable content address. Bound size, redirects, decompression ratio, and time. Verify signature, digest, signer trust, revocation, ABI, schema and policy.
7. Materialize the verified bundle. Verify the returned mapping binds the exact `RuntimeGenerationRef` to runtime snapshot and executable bundle digests.
8. Publish through the sealed serving activation handle. Do not expose raw `ServingPlane` publication methods.
9. Read back the serving pointer and verify exact artifact identity, snapshot identity and bundle identity. A matching sequence alone is insufficient.
10. Persist `published` acknowledgement with compare-and-swap on node incarnation, activation ID, authority event sequence and fencing epoch.
11. Run generation-bound readiness probes against the published generation. Probes must pin the generation and must not silently drift to a newer pointer.
12. Persist `ready` acknowledgement using the same exact identity tuple and a probe-report digest.
13. Re-read authority immediately before enabling admission. If activation ID, event sequence, epoch or target changed, mark work superseded and keep admission blocked.
14. Enable admission only for the exact current committed generation and current node incarnation. Persist `serving` state; if that persistence outcome is uncertain, admission policy must remain conservative.
15. On restart, ignore local `ready` state unless it matches the current process incarnation and current authority head. Rehydrate and probe again.

## 7. Durable node acknowledgement ledger

KF17's activation head/event log does not represent node-level rollout progress. KF18 requires a separate append-only node event history plus a current node projection.

Suggested logical key: `(authority_key, node_id)`.

Required fields:

- `authority_key`, `node_id`, `node_incarnation_id`;
- `activation_id`, `authority_event_sequence`, `fencing_epoch`;
- `generation`, `manifest_sha256`;
- `state`, `state_sequence`, `updated_at`;
- `runtime_snapshot_digest`, `executable_bundle_digest`;
- `verification_report_digest`, `readiness_report_digest`;
- `failure_code` (bounded enum; no arbitrary secret-bearing error text);
- `lease_until` / heartbeat metadata if node liveness is tracked.

Every state transition must be transactional: validate current state/version and activation identity, append immutable event, update projection. Unique constraints must prevent duplicate event sequence and conflicting state transitions. Node acknowledgements are observations, not authority to activate a generation.

Do not use an in-memory map, process-local mutex, or Redis cache as the only acknowledgement ledger.

## 8. Failure and recovery matrix

| Failure point | Required recovery | Admission |
|---|---|---|
| DB read unavailable | Retry with bounded backoff; retain last-known state only under explicit lease policy | Block unless a valid serving lease permits current committed generation |
| Authority changes during fetch | Mark old work superseded; discard staged artifact safely | Existing verified incumbent only |
| Artifact missing | Retry exact content address; never substitute latest | Block target |
| Signature/digest mismatch | Quarantine artifact and emit security event | Block target |
| ABI/schema incompatible | Record deterministic failure; require a new compatible generation | Block target |
| Crash during materialization | Restart from authority; clean abandoned staging by content identity | Block until rehydrated |
| Publish succeeds, response lost | Read local serving identity; if exact, proceed to durable acknowledgement; otherwise remain uncertain | Block |
| Publish fails before pointer swap | Retry only after verifying local pointer and current authority | Block target |
| Ack write commits, response lost | Read node projection by exact activation/incarnation/state identity | Block until reconciled |
| Readiness probe timeout | Keep published generation blocked; retry bounded probes or report failed | Block target |
| Authority advances after readiness | Supersede token; re-read and reconcile new head | Old node must not claim latest readiness |
| Node partitioned after ready | Enforce node lease/heartbeat expiry and egress/ingress policy | Depends on explicit lease policy; never assume ready forever |
| Node restarts with old local disk | New incarnation; ignore old readiness and reverify | Block until ready again |
| Old controller resumes | Database fencing rejects stale epoch; node rechecks authority before serving | Block stale work |
| DB failover / uncertain commit | Read exact activation ID and event sequence from new primary; never blindly retry with a new ID | Block until outcome known |
| Partial cluster rollout | Desired generation remains authoritative; report per-node convergence and enforce rollout policy | Per-node admission policy; no false cluster-wide convergence |

## 9. Concurrency and consistency hazards to test

- Two controllers prepare different targets against the same expected active generation.
- Controller A pauses after prepare; controller B acquires a higher fence and abandons A; A resumes and attempts commit.
- Two reconcilers on one node race to publish the same activation.
- Two node incarnations overlap during rolling restart; old process attempts a late readiness acknowledgement.
- Authority advances between final read and local admission enable. The implementation must define and enforce a lease/epoch mechanism that closes this TOCTOU window; a simple read-then-open sequence is insufficient under arbitrary partitioning.
- Node reports `ready` for activation A after activation B is committed.
- Event append succeeds but projection update fails (or vice versa); transaction must prevent split state.
- DB primary failover during COMMIT and acknowledgement loss.
- Duplicate/out-of-order node acknowledgements.
- Event history truncation, sequence gaps, projection tampering, duplicate node IDs, and node ID reuse.
- Manifest digest valid but executable bytes differ; manifest references missing/ambiguous blobs; signer revoked between fetch and activation.
- Local serving pointer has same generation number but wrong artifact or runtime bundle digest.

## 10. Acceptance gates

### Contract and state-machine gates
- Typed node identity, node incarnation, activation identity, and acknowledgement state contracts.
- Explicit transition validator with rejection of illegal, stale, duplicate-conflicting and regressive transitions.
- Idempotency keys for every externally retried operation.
- Fencing checked on every durable mutation, not only on controller activation.
- Exact artifact-to-runtime materialization proof.

### Persistence gates
- PostgreSQL and MySQL migrations with reversible migrations and parity tests.
- Transactional node projection + append-only event update.
- Unique/index constraints for authority/node/incarnation/activation/event sequence.
- Lock ordering documented and tested against deadlocks.
- Retention/compaction policy that preserves auditability and detects gaps.

### Serving gates
- Keep sealed serving publisher boundary.
- Publish exact materialized generation and read it back.
- Readiness token bound to activation ID, artifact digest, node incarnation and epoch.
- Admission gate revalidates current authority under a well-defined lease/epoch protocol.
- Restart always begins blocked and rehydrates from authoritative state.

### Qualification gates
- Unit tests for every transition and invariant.
- Property/state-machine tests with generated event interleavings.
- Multi-process tests using separate DB pools and independent node instances.
- Real PostgreSQL and MySQL tests, including failover/connection-loss scenarios where feasible.
- Kill -9 at every durable boundary; restart and prove convergence.
- Network partition, clock skew, delayed messages, duplicate delivery, and stale leader tests.
- Load tests for polling/notification fanout and acknowledgement write amplification.
- Full workspace compile, formatting, clippy, migration checks and regression suite.

## 11. Existing blockers that must not be papered over

1. `ServingBridge` does not consume `RuntimeActivationAuthority`.
2. No durable per-node acknowledgement contract/table is present in the inspected KF17 source.
3. No artifact resolver/materializer bridges the signed manifest identity to serving runtime/executable identities.
4. The current bridge's process-local `Activator` journal and pending slot cannot establish cross-host state.
5. Readiness is local and is not durably bound to node incarnation + activation ID + artifact digest.
6. A final database read followed by local admission enable has a TOCTOU race unless a concrete lease/fencing protocol governs the serving interval.
7. The uploaded environment cannot run Rust verification here because `rustc`/`cargo` are not installed. Any source change must be compiled and tested in a Rust-capable CI environment before being called implemented or complete.

## 12. Implementation order

- KF18.01: Add artifact materialization/verification contract and identity binding tests.
- KF18.02: Add node acknowledgement contracts and transition validator.
- KF18.03: Add PostgreSQL and MySQL node ledger migrations/adapters with transactional event + projection writes.
- KF18.04: Add node reconciler that reads KF17 authority and materializes exact artifacts.
- KF18.05: Integrate reconciler with sealed `ServingActivation`; keep admission blocked until durable readiness.
- KF18.06: Add restart, stale leader, uncertain commit, duplicate and partition regression harness.
- KF18.07: Run real DB, multi-process, full workspace and operational qualification; publish evidence and residual risks.

No milestone is complete solely because its types or migrations compile. Completion requires the relevant failure-injection and real-database acceptance gates above.


## 13. Implemented source increment and deviations from the proposal

The source implementation is now present in the KF18 increment. This section records what is actually implemented and which original acceptance gates remain open. It supersedes the worded “required” design steps above where the implementation uses a more concrete protocol.

### 13.1 Implemented contracts and persistence

- `platform/eghil-contracts/src/runtime_serving_node.rs` adds the per-node identity, incarnation, state projection, monotonic transition validator, ledger port, DB admission-lease value and admission authority port.
- PostgreSQL and MySQL each have node projection, append-only node event and admission lease tables, with paired up/down migrations.
- Both database adapters transactionally update the projection and append an event, use state-sequence CAS, make transition operation IDs idempotent, and check that current projection matches a contiguous immutable history.
- PostgreSQL uses RLS and the `eghil_platform` role. MySQL immutable-event triggers are included; production DB grants remain a deployment responsibility.

### 13.2 Implemented serving reconciliation

`platform/eghil-runtime-control/src/distributed_serving.rs` adds an opt-in reconciler. It reads the KF17 committed head, persists per-node transitions, calls a trusted artifact verification/materialization port, validates and hashes the `RuntimeSnapshot`, derives a serving `GenerationId` bound to manifest + executable bundle + runtime snapshot digests, publishes through the sealed serving authority, reads back the exact local serving identity, runs a generation-pinned readiness probe, persists `ready`/`serving` acknowledgements and obtains a DB admission lease before opening ingress.

The verifier and readiness report digests are computed by KF18 over bounded canonical report bytes and exact target identity. KF18 does not accept caller-supplied digest strings for these reports.

### 13.3 Lease cutover protocol replaces the read-then-open proposal

The original proposed final authority read immediately before admission is insufficient by itself: it has a TOCTOU window. The implementation uses a transactional DB lease instead:

1. Admission acquisition locks/validates the KF17 head and requires the exact active generation with no pending intent.
2. It validates the exact node incarnation and durable Ready/Serving projection against its latest immutable event.
3. It creates/refreshes a DB-clock admission lease for that exact activation.
4. The local serving cutoff is anchored before the RPC and reserves DB RPC time, actual in-flight request timeout, configured clock-skew bound and an extra safety margin.
5. KF17 `prepare` blocks new lease acquisition/renewal. KF17 `commit` takes the conflicting authority-head lock and refuses to switch while any incumbent activation lease remains live.
6. The node closes new ingress before the conservative local cutoff; existing requests have the configured request timeout to drain.

A node can continue on its existing lease while a pending activation is prepared, but cannot renew it. KF17 commit returns a conflict until the DB lease expires or the node drains and releases it; the caller retries commit. No internal sleep/poll loop is included.

A same-activation rejected/abandoned intent may advance the global KF17 event/fence counters. A still-running node retains its earlier active activation identity for lease renewal; a restarted process must use a fresh incarnation UUID and wait for the old lease to expire before taking over the stable node key.

### 13.4 Serving gate integration

`crates/runtime/src/serving/mod.rs` now checks the admission lease deadline inside the same lock used to pin a request generation. The sealed `ServingActivation` port exposes the actual request timeout; the reconciler rejects a config mismatch. The local deadline has both wall and monotonic expiry and fails closed on wall/monotonic divergence beyond the configured bound.

### 13.5 Important unresolved boundary: legacy hosts and fleet membership

The legacy `ServingBridge` still does not read KF17 or acquire KF18 leases. A process using that bridge is invisible to the cutover count and can continue serving an older generation. Consequently, every legacy serving process must be drained and stopped before relying on KF18 cutover protection.

The current source does not include an authoritative expected-node/fleet-membership registry. It cannot prove that every serving host has been registered, upgraded or decommissioned. The rollout precondition is therefore an external operations gate, not an enforced source invariant.

### 13.6 Trusted adapters remain incomplete

No production host implementation is supplied for:

- signed manifest and signer-chain verification, revocation, anti-replay and artifact fetch/decompression limits;
- deterministic runtime/executable materialization from verified bytes;
- staging cleanup for interrupted fetch/materialization;
- meaningful generation-pinned readiness checks;
- fleet inventory completeness and rollout orchestration.

The new traits are trust boundaries, not proof that host implementations are correct. These components require concrete implementation and independent acceptance tests.

### 13.7 Clock and database assumptions

The lease timestamps use PostgreSQL `clock_timestamp()` or MySQL `UTC_TIMESTAMP(6)`. These are wall clocks. The lease safety proof assumes bounded database/host clock offset, bounded wall/monotonic divergence, no forward database time step beyond the configured skew bound, and database failover that preserves those assumptions. Use clock slewing rather than clock steps and fault-test failover. If the deployment cannot guarantee this, a DB wall-clock TTL lease is not enough; a stronger monotonic fencing/lease service or per-request external fencing check is required.

### 13.8 Qualification status

Unit and ignored integration tests have been added. In this environment no Rust compiler/toolchain or live PostgreSQL/MySQL service is available, so compilation, cargo tests, migration execution, process-kill tests, partition tests, database failover tests and multi-host convergence are unverified. See the implementation report for the exact verification table. Do not label KF18 production-ready until all remaining gates have evidence.
