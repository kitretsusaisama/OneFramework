# KF18 Source Audit Report

## Result
The KF17 baseline was inspected and the KF18 distributed-serving source increment has now been added. This is a substantial implementation increment, not a production qualification sign-off.

## Original source findings
- `ServingBridge` used process-local `Activator` state and did not consume the KF17 durable activation authority.
- Pending serving publication was process-local and could not survive process loss as a durable node reconciliation record.
- No durable per-node applied/readiness acknowledgement ledger existed in the inspected KF17 baseline.
- KF17 signed-manifest identity and the serving runtime snapshot identity were separate identity domains.
- A final authority read followed by local ingress enable had a TOCTOU gap.

## KF18 work now present
- Typed node-incarnation, acknowledgement-state and admission-lease contracts.
- PostgreSQL and MySQL node projection/event ledgers with transactional projection+event updates, state-sequence CAS, idempotent operation handling and history/projection consistency checks.
- PostgreSQL and MySQL admission lease adapters using database time and exact KF17 active-head/node-readiness binding.
- KF17 commit barriers that refuse cutover while incumbent KF18 admission leases are live.
- Serving-plane admission deadlines enforced under the generation publication/admission lock.
- An opt-in distributed serving reconciler that fetches/verifies/materializes, hashes its own runtime snapshot binding, publishes through the sealed serving port, validates readiness evidence, persists state and acquires the admission lease before opening ingress.
- PostgreSQL/MySQL paired migrations, regression test source and operating procedure.

## Important residual risks
1. `ServingBridge` remains a legacy process-local path. It is not automatically enrolled in the KF18 lease barrier. All legacy serving processes must be stopped/drained before relying on the KF18 cutover guard.
2. There is no authoritative expected-node/fleet membership registry. Source cannot prove every serving host is upgraded, enrolled or decommissioned.
3. Concrete production implementations of signed-manifest verification/revocation, bounded artifact retrieval, deterministic runtime materialization and meaningful readiness probes remain host trust ports, not repository-supplied complete adapters.
4. Lease expiry uses DB wall-clock time. The safety argument assumes bounded DB/host clock offset and no forward time jump/failover step outside configured skew bounds.
5. No full crash/kill, network partition, multi-host or DB failover qualification has run.

## Verification
- KF18 source guard: 17/17 source-static checks passed.
- KF11 ingress guard: 26/26 source-static checks passed; it still reports 7 acceptance blockers.
- KF12 adapter-contract guard: 42/42 source-static checks passed.
- KF13 async-execution guard: 27/27 source-static checks passed.
- KF15 release guard: 32/32 source-static checks passed.
- Rust compilation, formatting, Clippy and native tests were not run because `cargo`, `rustc` and `rustfmt` are unavailable.
- Live PostgreSQL/MySQL migrations and integration tests were not run; database executables/services are unavailable.

## Verdict
KF18 source implementation is present. It is **not accurate** to claim production-ready end-to-end distributed activation until the trusted host ports, complete fleet cutover, DB clock/failover assumptions, live PG/MySQL tests, multi-process fault tests and native Rust CI gates are satisfied.
