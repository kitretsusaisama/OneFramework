# KF18 implementation report — durable distributed serving activation

**Implementation baseline:** `KELSON_NO_REBUILD_DURABLE_AUTHORITY_INCREMENT.zip` (KF17 durable authority increment)

**Result:** KF18 source implementation increment added. **Not production-qualified.**

## 1. Implemented in this source increment

### Contracts and state machine

- Added `RuntimeServingNodeIdentity`, `RuntimeServingNodeRecord`, `RuntimeServingNodeTransition`, `RuntimeServingNodeStatus`, and `RuntimeServingNodeLedger`.
- Added `RuntimeServingAdmissionLease` and `RuntimeServingAdmissionAuthority`.
- State transitions are monotonic and CAS-protected by per-node `state_sequence`.
- A new process incarnation cannot take over the same stable node key while its previous database lease is live.
- Readiness requires a report digest; failed transitions require a bounded failure code.

### PostgreSQL and MySQL durability

- Added paired up/down migrations for node projection, immutable node events and admission leases.
- Added PostgreSQL and MySQL node-ledger adapters.
- Added PostgreSQL and MySQL DB-clock lease adapters.
- Projection update and append-only event insert occur in one transaction.
- Reads validate event-history continuity and ensure the current projection exactly matches its latest immutable event.
- Operation IDs detect exact retry reuse and reject payload-conflicting reuse.
- PostgreSQL restricts access to the `kelson_platform` role and does not grant event mutation or lease deletion. MySQL event mutation is blocked with triggers; production grants must be configured by deployment.

### KF17 cutover integration

- PostgreSQL and MySQL KF17 `commit` paths now refuse generation cutover while any incumbent activation admission lease remains live.
- The KF17 head lock serializes prepare/commit against admission acquire/renew.
- The caller retries commit after graceful drain or database lease expiry; the commit path does not sleep/poll internally.

### Serving-plane integration

- Added `AdmissionLeaseDeadline` with monotonic and wall-clock deadlines anchored before lease RPC.
- The local deadline reserves combined DB RPC budget, actual request timeout, clock-skew bound and safety margin.
- Admission expiry is checked under the same lock that pins the generation for a request.
- The actual `ServingPlane` request timeout is exposed through the sealed `ServingActivation` port and must exactly match KF18 configuration.
- Added `DistributedServingReconciler`, initially fail-closed, which reads KF17 authority, fetches/verifies the exact artifact through a trusted host port, materializes and hashes the runtime snapshot, publishes through the sealed serving handle, verifies the local pointer, probes the exact generation, persists Ready/Serving evidence, acquires a DB admission lease and only then opens ingress.
- Admission lease identity is deterministic for the exact node incarnation and activation, allowing an uncertain lease-acquire retry to refresh the same lease rather than create a second one.
- Pending activation blocks new lease acquire/renew; existing leases remain bounded, enabling safe drain before cutover.

### Regression tests added

- Contract transition and identity tests.
- Serving deadline tests for RPC/request/skew/safety reserve and wall-clock divergence.
- Artifact identity and canonical verifier-report binding tests.
- Ignored real-database tests for PostgreSQL and MySQL that exercise Ready → lease acquire, idempotent acquisition, restart-incarnation exclusion, pending-intent renewal rejection, commit blocked by a live lease, release and successful commit.

## 2. Important design decisions and constraints

### Legacy bridge is not transparently migrated

The existing `ServingBridge` remains process-local and does not participate in KF18 leases. KF18 is an explicit opt-in reconciler that claims the `ServingPlane`'s single sealed publisher authority. A production rollout must drain and stop every legacy serving process before relying on the KF17/KF18 cutover barrier. The current workspace does not contain an authoritative expected-node/fleet-membership registry, so it cannot automatically prove that every serving host has been upgraded or decommissioned.

### Artifact and readiness adapters remain trusted host implementations

KF18 validates the adapter outputs and computes its own snapshot/verification/readiness report digests, but the repository does not yet supply a concrete production implementation of signature verification, signer revocation, anti-replay, bounded artifact fetch/decompression, ABI/schema policy, deterministic handler materialization, staging cleanup, or meaningful readiness checks. The trust port implementations must be built and independently qualified before serving real traffic.

### Lease correctness depends on bounded clock behavior

PostgreSQL `clock_timestamp()` and MySQL `UTC_TIMESTAMP(6)` are wall clocks, not a portable monotonic clock. The conservative serving deadline assumes bounded DB/host clock offset and no database forward time step/failover jump beyond the configured skew bound during a lease. Deployment must use controlled clock discipline and test DB failover. If this cannot be guaranteed, a DB lease alone is insufficient; per-request fencing validation or a stronger external lease authority is required.

## 3. Source locations

- Contracts: `platform/keel-contracts/src/runtime_serving_node.rs`
- Reconciler: `platform/keel-runtime-control/src/distributed_serving.rs`
- PG node ledger: `crates/adapters/src/database/postgres/runtime_serving_node.rs`
- MySQL node ledger: `crates/adapters/src/database/mysql/runtime_serving_node.rs`
- PG admission lease: `crates/adapters/src/database/postgres/runtime_serving_admission.rs`
- MySQL admission lease: `crates/adapters/src/database/mysql/runtime_serving_admission.rs`
- KF17 PG cutover guard: `crates/adapters/src/database/postgres/runtime_activation.rs`
- KF17 MySQL cutover guard: `crates/adapters/src/database/mysql/runtime_activation.rs`
- Serving ingress deadline: `crates/runtime/src/serving/mod.rs`
- Sealed serving port: `crates/runtime/src/serving/port.rs`
- PG/MySQL migrations: `database/migrations-pairs/20261126000002_kf18_serving_nodes_and_admission_leases.*`
- Database tests: `crates/adapters/tests/kf18_distributed_serving_tests.rs`

## 4. Verification status

| Check | Status | Evidence / limitation |
|---|---|---|
| Original ZIP extracted and workspace inspected | Passed | Full source baseline extracted |
| Source changes and module exports inspected | Passed | Static source inspection |
| PG/MySQL migrations added | Passed | Up/down pairs and single-file mirrors |
| Migration mirror identity | Passed | KF18 source guard compared PostgreSQL and MySQL mirrors byte-for-byte |
| ZIP CRC/integrity | Passed | Full source ZIP and patch ZIP CRC checks passed; patch overlay reconstructs the full bundle exactly |
| SHA-256 file manifest | Passed | 3,539 workspace files verified against the generated manifest; manifest self-hash is excluded by design |
| Rust compile / cargo test | Not run | `cargo`, `rustc` and `rustfmt` are not installed in this environment |
| PostgreSQL integration test | Added, not run | Requires migrated live PostgreSQL and `kelson_platform` role |
| MySQL integration test | Added, not run | Requires migrated live MySQL and deployment grants |
| Multi-host / process-kill / network-partition test | Not run | No cluster harness or live DB endpoints available |
| Production artifact verifier/materializer | Not implemented | Host trust-port implementation required |
| Production readiness probe | Not implemented | Host-specific meaningful checks required |
| Legacy-serving fleet migration proof | Not implemented | Requires deployment/fleet inventory and external rollout gate |

## 5. Source-guard verification

The following source-level guards were executed successfully. They inspect source contracts and selected static properties; they are not substitutes for compilation or runtime tests.

| Guard | Result | Evidence class |
|---|---:|---|
| KF18 distributed-serving source guard | 17/17 | Source-static only |
| KF11 ingress source guard | 26/26 | Source-static only; script reports 7 acceptance blockers |
| KF12 adapter-contract source guard | 42/42 | Source-static only |
| KF13 async-execution source guard | 27/27 | Source-static only; database/native/multi-process qualification remains not run |
| KF15 release source guard | 32/32 | Source-static only; native Rust/KMS/HSM/OS qualification remains not run |

The KF18 guard checks typed node/admission contracts, legal terminal transitions, PG/MySQL ledger and lease source structure, KF17 commit lease barriers, serving ingress deadline enforcement, exact request-timeout matching, deadline reserve composition, KF18-computed snapshot identity, readiness binding, migration mirror parity and presence of ignored PG/MySQL regression tests.

## 6. Release verdict

**Source increment: implemented with material qualification gaps.**

KF18 now contains the durable contracts/adapters, lease-based admission primitive, serving reconciliation logic and KF17 cutover integration. It is not accurate to claim “end-to-end distributed serving activation complete” or “production-ready” until the trusted host adapters, all-node rollout, clock/failover tests, database integration tests, multi-process fault tests and full Rust CI gates have passed.
