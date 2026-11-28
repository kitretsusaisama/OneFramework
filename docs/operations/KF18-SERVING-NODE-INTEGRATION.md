# KF18 — Serving-node integration and operating procedure

**Status:** source implementation increment present; production qualification outstanding.

This document describes the opt-in KF18 path added beside the existing process-local `ServingBridge`. KF18 does not automatically replace or wrap the legacy bridge.

## 1. Required deployment shape

Every process that can admit production requests for a KF17 authority must use the KF18 `DistributedServingReconciler` and the same KF17 database authority. A process still using the legacy `ServingBridge` is not visible to the KF18 admission-lease table. The KF17 cutover barrier therefore cannot protect a legacy process.

Before relying on the barrier:

1. Stop new admissions through every legacy serving process.
2. Drain in-flight requests and stop those processes.
3. Deploy the KF18 serving path to every serving node.
4. Assign each host a stable, operator-managed `node_id` and a fresh random `node_incarnation_id` on every process start.
5. Confirm that each active node has reached durable `serving` state and holds a database admission lease.
6. Only then enable normal KF17 generation cutovers.

This deployment gate is operational, not self-discovering. The current source does not contain a complete authoritative fleet-membership registry, so it cannot prove that an unknown or legacy process has been decommissioned.

## 2. Database migrations and credentials

Apply migrations in order:

1. KF17 durable runtime activation authority.
2. KF18 serving-node ledger and admission leases.

PostgreSQL migration pair:

- `database/migrations-pairs/20261126000002_kf18_serving_nodes_and_admission_leases.up.sql`
- `database/migrations-pairs/20261126000002_kf18_serving_nodes_and_admission_leases.down.sql`

MySQL migration pair:

- `database/migrations-pairs/20261126000002_kf18_serving_nodes_and_admission_leases.mysql.up.sql`
- `database/migrations-pairs/20261126000002_kf18_serving_nodes_and_admission_leases.mysql.down.sql`

The single-file mirrors live under `database/migrations/` and `database/migrations-mysql/`.

PostgreSQL adapters require `current_user = 'kelson_platform'`; the migration grants the platform role access to the node projection and lease projection, and read/insert access to immutable node events. `DELETE` is not granted on the lease table; release is an update that expires the lease. MySQL has append-only event triggers but no equivalent role-name check in the adapter; provision a dedicated least-privilege database principal and grant only the operations required by KF17/KF18.

Do not run the application role as a table owner or superuser. PostgreSQL RLS is not a meaningful boundary for a superuser or `BYPASSRLS` role.

## 3. Serving-plane ownership

KF18 requires one sealed `ServingActivation` handle. The `ServingPlane` publisher authority is single-claim:

- Construct the serving plane with the exact configured per-request timeout.
- Call `ServingPlane::claim_activation_authority()` once.
- Pass that handle to one `DistributedServingReconciler`.
- Do not also instantiate `ServingBridge` against the same plane.
- Do not publish directly through another path after the claim.

The reconciler constructor rejects a `DistributedServingConfig.request_timeout` that differs from the actual `ServingPlane` request timeout.

## 4. Required trusted host ports

The host must implement both trusted ports:

### `RuntimeGenerationArtifactPort`

`fetch_and_verify` must fetch by immutable manifest identity, enforce byte/size/decompression/redirect/time bounds, verify the signed canonical manifest and signer chain, enforce revocation and anti-replay rules, hash the actual executable bytes, and return the bounded canonical verifier report. It must not trust manifest-supplied digest metadata as proof of fetched bytes.

`materialize` must materialize only from the opaque verified staging handle and deterministically derive the `RuntimeSnapshot`, resolved behaviour, and handler table from the exact verified artifact. KF18 validates the snapshot and computes its digest itself, but cannot independently prove that a host implementation derived the handlers from those bytes. That remains a trusted-adapter acceptance gate.

The port must garbage-collect abandoned staging handles after a bounded retention period. KF18 does not yet provide a cross-process staging cleanup service.

### `RuntimeServingReadinessProbe`

The probe must pin and exercise the exact supplied serving `GenerationId`, activation ID, and manifest identity. It returns bounded canonical report bytes. KF18 binds and hashes the report itself; the adapter must make the report meaningful (real startup/readiness/route/dependency checks), not simply return a success string.

These are trust boundaries. The repository currently supplies the interfaces and validation boundary, not a concrete production artifact verifier, materializer, or readiness implementation.

## 5. Startup and lifecycle

At process startup:

1. Generate a new random process incarnation UUID. Never reuse it across restarts.
2. Build the KF17 `RuntimeActivationAuthority`, KF18 `RuntimeServingNodeLedger`, and KF18 `RuntimeServingAdmissionAuthority` adapters using the platform database principal.
3. Create the trusted artifact and readiness adapters.
4. Claim the serving plane's activation authority exactly once.
5. Construct `DistributedServingReconciler` with stable authority/node IDs and the exact serving timeout.
6. Keep ingress blocked until `reconcile()` succeeds.
7. Run `reconcile()` on startup and after authority-change notifications or bounded polling intervals.
8. Call `renew_admission_lease()` on a schedule that leaves enough margin for the configured DB RPC budget, request timeout, clock-skew bound, and safety margin.
9. On graceful shutdown, call `drain()` before stopping the listener/process.

A database outage does not create a new lease. A process may continue using only its previously granted local lease, and the local deadline closes new admissions conservatively. If renewal is ambiguous or rejected, the reconciler blocks ingress.

## 6. Lease timing contract

`DistributedServingConfig` contains:

- `admission_lease_ttl`: 1–60 seconds;
- `admission_rpc_budget`: bound for the full pre-open sequence (lease acquire plus durable `serving` acknowledgement), and the renewal RPC;
- `request_timeout`: must exactly equal the real `ServingPlane` timeout;
- `max_clock_skew`: a deployment bound for the combined DB/host clock relationship and host wall/monotonic divergence;
- `admission_safety_margin`: additional reserve.

The local cutoff is anchored immediately before the database RPC and subtracts all four reserves from TTL. The serving plane checks this cutoff inside the same publication/admission lock used to pin a request generation. In-flight requests are bounded by the real per-request timeout, so old in-flight work has time to drain before database expiry.

The lease proof assumes database time does not jump forward outside the configured skew bound between lease issue and expiry, database failover does not violate that assumption, and all serving nodes use the same bounded clock discipline. Use clock slewing rather than time steps. A wall-clock step, host suspend, or wall/monotonic divergence outside the bound fails closed locally. The implementation cannot make a non-monotonic database clock safe by itself.

## 7. Cutover semantics

KF17 `prepare` makes a pending intent visible and blocks new KF18 lease acquisition/renewal. Existing incumbent nodes may continue admitting only until their already-issued conservative local cutoff. KF17 `commit` holds the authority-head lock and refuses to commit while any incumbent activation's database lease remains live.

The lock order is:

1. KF17 authority head;
2. serving-node projection / immutable readiness event;
3. admission lease row.

Acquisition/renewal takes a shared lock on the KF17 head; commit takes the conflicting update lock. A commit conflict is expected while leases are live. The caller must retry commit after the nodes drain or database leases expire. There is no built-in wait loop or automatic backoff scheduler in this increment.

A rejected or abandoned intent may advance KF17 event/fence counters without changing the active activation. The same live node process retains its earlier active identity and can renew that exact activation after the pending intent is cleared. A new process incarnation still waits for the prior process lease to expire before taking over the stable node ID.

## 8. Operational signals and incident handling

At minimum, hosts should export metrics/log events for:

- current authority activation ID, generation and manifest digest;
- node ID/incarnation and durable node state/state sequence;
- artifact fetch/verification/materialization durations and failure codes;
- runtime snapshot, executable bundle, verification-report and readiness-report digests;
- DB lease ID, remaining local lease window and renewal outcome;
- serving generation sequence and `GenerationId`;
- ingress blocked reason and in-flight request count;
- KF17 commit conflicts caused by live incumbent leases.

Do not log raw verification reports, secret-bearing exception strings, signing keys, bearer URLs or arbitrary artifact handles.

If a node has uncertain artifact identity, readiness evidence, or lease renewal, keep it blocked and reconcile from the authoritative head. Do not manually edit the serving-node projection or event history to make a rollout appear converged.

## 9. Remaining qualification work

Before production:

- implement and review the real artifact verifier/materializer and readiness probe;
- wire KF18 into every production serving host and remove legacy `ServingBridge` serving from that authority;
- validate DB clock failover and time-step behavior under fault injection;
- run the ignored PostgreSQL and MySQL integration tests against supported server versions;
- run multi-process/multi-host tests with independent pools, restart, kill -9, packet loss, DB commit-response loss, stale incarnations and concurrent prepare/commit;
- add property/state-machine tests and concurrency/deadlock tests;
- run the full Rust workspace build, fmt, clippy and regression gates in CI;
- provide operational proof that the deployed node inventory is complete and no unregistered serving process can accept traffic.
