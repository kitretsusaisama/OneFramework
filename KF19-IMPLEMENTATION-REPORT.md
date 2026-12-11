# KF19 Implementation Report — Authoritative Fleet Membership and Legacy Bridge Retirement

**Implementation date:** 2026-11-26  
**Baseline:** `EGHIL_KF18_DISTRIBUTED_SERVING_IMPLEMENTATION.zip`  
**Status:** Source increment implemented; runtime and production qualification remain open.

## Executive result

KF19 adds a database-authoritative expected-serving-node inventory and explicit lifecycle for each stable serving node. It binds enrollment to a process incarnation, protocol floor and capability-profile digest; records membership transitions append-only; blocks serving admission unless the exact member is enrolled; and provides an irreversible legacy-bridge retirement seal with explicit inventory re-attestation after roster additions.

KF17 activation cutover now consults the KF19 fleet barrier. KF18 lease acquisition and renewal require KF19 membership before and after the legacy seal. The legacy `ServingBridge` is no longer exported by the normal `serving-bridge` feature; it is available only through the explicit `legacy-serving-bridge` migration feature.

This is a source implementation increment, not production qualification. The environment does not have Cargo/Rust, PostgreSQL, MySQL or Docker, so compilation, native tests, migration execution and distributed fault tests were not run.

## Implemented scope

### KF19.01 — Shared fleet membership contract

- Added `RuntimeServingFleetAuthority`, `RuntimeFleetMemberRecord`, membership transitions and fleet status.
- Added states `Expected`, `Enrolled`, `Serving`, `Draining`, `Drained`, `Retired` and `Quarantined`.
- Added CAS-bound, monotonically increasing per-member membership epochs and a fleet-wide epoch.
- Binds enrollment to stable node ID, non-nil process incarnation, protocol version >= 19 and a SHA-256 capability-profile digest.
- Rejects process-incarnation replacement except through `Drained -> Enrolled`.
- Retired is terminal; quarantine requires a bounded failure code and can only resolve to Retired.
- Roster digest is stable, order-independent, duplicate-safe and binds the authority key plus sorted stable node IDs.

### KF19.02 — Privileged fleet-management facade

Added `RuntimeFleetManager` operations for expected-node declaration, enrollment, begin-drain, confirm-drained, quarantine, retirement, status and reviewed inventory sealing. The facade is typed; the host application must provide authenticated/authorized transport handlers and retain operator/change-ticket approval evidence.

### KF19.03 — PostgreSQL and MySQL durable authorities

- Added transactional adapters and paired migration up/down files.
- Membership projection and append-only event append commit in one transaction.
- Operation IDs are idempotent for the exact same serialized payload; conflicting reuse is rejected.
- Per-node event histories are checked for continuity and exact projection equality.
- Fleet-head increments are checked against a contiguous cross-table event history covering member transitions and seal/re-attestation events.
- PostgreSQL uses platform-only RLS and append-only event triggers.
- MySQL uses InnoDB and append-only triggers, with a restricted service-account privilege boundary.
- Quarantine denies future database admission/renewal but deliberately preserves the outstanding lease expiry. The local serving deadline is conservative and precedes DB expiry, so a later retirement/cutover cannot treat the host as drained prematurely. Immediate remote process termination remains an external containment responsibility.

### KF19.04 — Expected inventory and irreversible legacy seal

- The declared expected-node roster is explicit; absent heartbeat data is not treated as proof that a node does not exist.
- Initial sealing requires each declared member to be Serving with exact KF18 serving evidence and a live DB-clock admission lease, or Retired with no live lease.
- The legacy seal is sticky and recorded in immutable head events.
- Adding a new member after sealing invalidates `inventory_complete` in the same database transaction/trigger path.
- A sealed-but-incomplete head is representable and blocks serving lease acquire/renew and KF17 cutover.
- Re-attestation records `inventory_attested`, preserves the original `sealed_at`, and never re-enables the legacy bridge.

### KF19.05 — KF18 serving and admission integration

- Reconciliation requires explicit enrollment and exact process-incarnation match; it does not auto-enroll Drained members.
- Fleet Serving can only be recorded after exact KF18 durable Serving evidence and a live admission lease exist.
- Admission acquisition requires Enrolled or Serving; renewal requires Serving.
- Admission checks the immutable member event and roster integrity under the established KF17 -> KF18 -> KF19 lock order.
- Draining blocks renewals; the serving host closes its local ingress first, releases/lets the lease expire, then confirms Drained.
- The preflight eligibility read verifies the fleet head, roster digest and immutable member history rather than trusting only a current projection row.

### KF19.06 — KF17 cutover barrier

The PostgreSQL and MySQL KF17 commit paths lock the KF19 fleet head. Once the legacy seal exists, activation commit refuses an incomplete inventory or members in Serving, Draining, Expected or Quarantined states. The pre-existing KF18 incumbent-lease barrier remains independently active. Enrolled, Drained and Retired members are allowed at cutover so enrolled hosts can reconcile the newly committed generation afterward.

### KF19.07 — Legacy bridge retirement boundary

- `ServingBridge` module and public re-export require `legacy-serving-bridge`.
- Normal `serving-bridge` enables KF18 distributed reconciliation and fleet management without enabling the process-local legacy bridge.
- The old feature remains only for controlled migration/test binaries.
- This source gate does not kill an already-running old process or invalidate stale deployment templates; actual process retirement must be verified by the host/orchestrator fleet outside the database.

### KF19.08 — Regression and operations assets

- Added contract unit tests for monotonic transitions, process-incarnation protection, terminal retirement, quarantine resolution, stale epochs and deterministic roster hashing.
- Added ignored PostgreSQL and MySQL integration tests for enrollment, serving evidence, initial seal, roster mutation, blocked renewal, re-attestation, drain, lease release and activation cutover.
- Updated KF18 DB integration tests to enroll fleet members before admission lease acquisition and transition them to Serving afterward.
- Added architecture, rollout and distributed-failure qualification documentation.

## Main source paths

- `platform/eghil-contracts/src/runtime_serving_fleet.rs`
- `platform/eghil-runtime-control/src/fleet_management.rs`
- `platform/eghil-runtime-control/src/distributed_serving.rs`
- `crates/adapters/src/database/postgres/runtime_serving_fleet.rs`
- `crates/adapters/src/database/mysql/runtime_serving_fleet.rs`
- `crates/adapters/src/database/postgres/runtime_serving_admission.rs`
- `crates/adapters/src/database/mysql/runtime_serving_admission.rs`
- `crates/adapters/src/database/postgres/runtime_activation.rs`
- `crates/adapters/src/database/mysql/runtime_activation.rs`
- `database/migrations-pairs/20261126000003_kf19_serving_fleet_membership.*.sql`
- `database/migrations/20261126000003_kf19_serving_fleet_membership.sql`
- `database/migrations-mysql/20261126000003_kf19_serving_fleet_membership.sql`
- `crates/adapters/tests/kf19_serving_fleet_tests.rs`

## Verification performed

The KF19 source-static guard passed **48/48** checks in the final source state. The KF18 source-static guard passed **17/17**. The paired PostgreSQL and MySQL up-migration files were byte-compared with their deployable migration mirrors and matched. The KF19 guard script passed Python bytecode compilation. Existing KF11, KF12, KF13 and KF15 source guards were also run; their results are reported in `docs/operations/KF19-VERIFICATION-RESULTS.md`.

Static source guards inspect source text and file relationships. They do not parse or compile Rust, execute SQL, or prove transaction isolation/failure semantics.

## Explicitly NOT RUN

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- Rust unit/integration tests under any feature set
- PostgreSQL and MySQL migration apply/rollback
- Ignored PostgreSQL/MySQL KF19 integration tests
- Multi-process, network-partition, database-failover, clock-skew, suspend/resume and SIGKILL fault injection
- External inventory reconciliation and actual legacy-host shutdown verification

The required binaries (`cargo`, `rustc`, `rustfmt`, `psql`, `mysql`, `docker`) were not present in this execution environment.

## Remaining deployment/production blockers

1. **External inventory completeness:** the database cannot discover an unregistered machine. Reconcile every orchestrator workload, VM, autoscaling group, sidecar, endpoint, manually managed host and stale deployment template before sealing.
2. **Legacy process termination:** a compiled feature gate cannot stop a process already running an older binary. The rollout operator must drain/stop and verify all legacy processes externally before sealing.
3. **Admin transport and authorization:** the typed `RuntimeFleetManager` facade exists, but an authenticated administrative HTTP/CLI surface and durable operator approval/change-ticket record must be supplied by the host control plane.
4. **Host trust boundaries:** validate host identity, capability evidence and process incarnation using the platform's actual identity/attestation mechanism; do not accept operator-supplied strings from an untrusted API.
5. **KF18 production adapters:** trusted signature verification, signer revocation, bounded download/decompression, deterministic materialization and generation-pinned readiness probes remain deployment-specific responsibilities.
6. **Clock and failover qualification:** configure database-primary routing and prove the database/host skew bound used by the local admission-deadline calculation.
7. **Native and DB qualification:** all Rust, PostgreSQL, MySQL and chaos tests must pass before production sign-off.

## Verdict

The KF19 source integration and reproducible source packaging are complete for this increment. KF19 is **not production-qualified** until all mandatory native, database, external inventory, legacy-host retirement and distributed failure gates are executed and evidenced.
