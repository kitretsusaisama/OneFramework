# KELSON RF08–RF18 — Implementation Status and Release Decision

**Snapshot date:** 2026-11-28  
**Disposition:** implementation increment with multiple open acceptance blockers; not complete and not production-qualified.

## Workstream disposition

| RF | Source work completed in this increment | Release status | Blocking evidence still required |
|---|---|---|---|
| RF08 | Package/dependency/reverse-consumer evidence generator; target override and workspace alias resolution; metadata false-positive tests; refreshed JSON/CSV inventory; governance-state preservation now tested — the inventory provably cannot report an unapproved package as approved | `PASS_STATIC` / governance open | 79 owner assignments and 79 canonicality approvals (the *decisions*, not the reporting — state preservation is now tested); source-derived consumer graph reviewed by maintainers |
| RF09 | State/deadline boundary analysis; identified monotonic vs UTC wall-clock semantics as distinct; state wire format pinned and monotonic-not-persistable proved; wire-consumer inventory answered; RF09-002's cross-host comparability established by source audit; full call-site map produced, showing `ModuleState` is the shipped authority and surfacing a fifth enum (`application::ApplicationState`) with two unrouted application machines | `PARTIAL` | `ApplicationState`/`AppState` axis reconciliation (three costed options recorded; needs a maintainer decision, not analysis); deadline property tests and approved semantic owner; live PostgreSQL/MySQL run of the deadline lanes |
| RF10 | Provider readiness, reverse rollback/shutdown, staged dynamic registration, duplicate-safe services, state/health reporting and host teardown wiring; refused-bind teardown, external-stop drain and failing-teardown reporting executed against a real listener | `TESTS_GREEN` | Optional-provider semantics, concurrency and graceful-drain qualification; Ctrl+C and an axum post-bind serve error remain unexecuted (both drive branches already covered) |
| RF11 | Duplicate-safe command bus; exact declared-operation closure API; immutable plan bootstrap; demo validates final operation set before plan publication; declared-vs-compiled execution profile and module version both bound at the closure check (version only where a handler states one, so first-party and WASM handlers are each refused honestly); every route bound to one service entry with an agreeing profile at plan construction (fixing a real route-file profile drift); auth, pinned capability and the plan's middleware chain all ordered before handler invocation with the handler table unreachable around them; error/response wire contract and request-side schema validation closed, pinned and fail-closed in the deployed host; discovered-manifest → plan → bus → real HTTP dispatch proved end-to-end; the deployed host's own edge suites executed, exposing and closing a public-route 401 where the shared live-identity gate demanded a stored row for the credential-less anonymous principal | `PARTIAL` | Six required items are done. The published facade **does** build an ingress: `framework/keel/Cargo.toml:54` carries the `runtime` edge (feature `http`), `builder.rs:107` has `with_router`, and `framework/keel/tests/facade_serving_plane_ingress.rs::a_facade_only_application_serves_through_the_canonical_plane` proves a facade-only app mounts the canonical `ServingPlane` and serves a real request (re-verified green 2026-12-05: 1 passed; the earlier "builds no HTTP router" line was stale). Residual, not a gap: the `ApplicationPlan`→`RadixRouter` mapping is supplied by the app, by design. Policy revision and generation are carried *and signed* by the execution context (`AuthorizationSnapshot.revision`, `RuntimeSnapshot` generation, tamper-tested) rather than by either plan shape — no second carrier was needed |
| RF12 | Signed executable-artifact manifest (`ExecutableArtifactManifest`) and handler-byte → generation binding implemented; cutover pinning and prune-after-last-lease qualified | `PARTIAL` | Verified: `cargo test -p keel-runtime-control --features "serving-bridge,fleet-trust-enforcement" --lib` → 56 passed (altered/unsigned/missing handler bytes refused with an intact-set control; digest bound into the generation ID); `cargo test -p runtime --lib` → 16 passed (a request pins its handler bundle until its lease drains). Still open: no committed host-side `RuntimeGenerationArtifactPort` calls `verify_signed` yet, and executable-closure reconstruction on recovery is unwired. Audited 2026-12-04: the reconciler that would consume a port has zero construction sites, `materialize` needs a real `RadixRouter`-backed behaviour (not a fetch wrapper), and no crate holds both the trait edge and a store edge without breaching D-62 — so the gap is stated, not silently skipped |
| RF13 | Control/serving authority split and existing bridge mapped; the activation journal's single-process crash lanes are now executed | `PARTIAL` | Verified: `cargo test -p keel-runtime-control --test fault_battery` → 17 passed — a kill between the `prepared` and `activated` appends leaves no dangling intent (generation 1 keeps serving), a completed activation refuses an old-generation boot, an epoch raise survives restart, and a torn tail / corrupt mid-file line fail closed. Still open: durable multi-store reconciliation, DB-backed fencing, multi-host race tests |
| RF14 | Outbox/inbox, adapter scopes, SQL structures and migration inventory reviewed | `OPEN` | Atomic domain+outbox and inbox transactions, least-privilege tenant tests, PG16/MySQL8 live conformance |
| RF15 | Existing opaque `VerifiedExecutionContext` compared with serving principal boundary; serving principal made unforgeable (RF15-001) and now carries a monotonic expiry plus an issuer revocation epoch, re-checked at dispatch (RF15-003); a principal is now honoured only by the plane that minted it (RF15-004), closing the cross-plane hole the earlier "`principal_issuer()` is `pub`" note was pointing at | `PARTIAL` | Live RLS and MySQL tenant lanes still need a real database. `principal_issuer()` stays `pub` deliberately: it is the same capability `handle` implies, and the four integration tests need it to mint a capability-bearing principal (`Anonymous` can only produce none); the actual leak was cross-plane trust, now closed. Verified: `cargo test -p runtime --lib serving::` → 11 passed; `p31_ingress_router_tests` 5 passed; `serving_deadline_cancellation_tests` 7 passed; `keel-runtime-control` `serving_bridge_tests` 14 passed |
| RF16 | Facade module-manifest discovery, graph compile, ApplicationPlan attach, path containment and signed installation/hot activation/revocation under live leases are wired; operator lifecycle commands added (`kelson module` install/verify/audit/revoke/rollback/activate/disable) | `PARTIAL` | Verified: `cargo test -p keel-console --bin kelson module_ops` → 2 passed. Active verbs go over the demo host's authenticated admin edge (the serving activation handle is in-process); crash recovery and partially-staged rollback remain untested |
| RF17 | Existing compatibility engine and migration/version boundaries mapped; the supported-skew window is now enforced at both ends — `VersionMatrix` and `CompatibilityEngine` both bound the declared maximum, which neither did before | `OPEN` | A checked-in release conformance matrix binding real binary/module/schema/migration/policy versions across a supported skew, and live PostgreSQL/MySQL upgrade/rollback conformance |
| RF18 | P0 continuation CI job added; existing KF18–KF23 workflows/guards audited and guard/test drift corrected | `PARTIAL` | GitHub run tied to commit, pinned Rust build/test/clippy, real database/chaos/load tests, signed release evidence |

## Verified checks

| Evidence | Result |
|---|---:|
| RF08 package inventory | 79 packages / 79 manifests |
| P0 source guard | 37/37 |
| Focused Python regression selection | 134/134 |
| KF18 source guard | 17/17 |
| KF19 source guard | 48/48 |
| KF20 source guard | 41/41 |
| KF21 source guard | 46/46 |
| KF22 source guard | 83/83 |
| KF23 source guard | PASS; 102 manifests and 475 locked package/version tuples unchanged from RF07 baseline |
| KF00 | PASS; 79 workspace members / 100 parsed manifests / 0 blockers / 3 warnings |
| KF01 | REVIEW_REQUIRED; 721 edges / 0 dependency blockers / 181 governance warnings |
| KF02 | REVIEW_REQUIRED; 43/49 / 0 blockers / 6 warnings |
| RF11 demo-host edge (2026-12-04) | `routing_edge_integration` 8/8; `hot_reload` 8/8; `validation_edge_integration` 6/6; `http_integration` 86/104 (18 pre-existing, unrelated) |
| RF11 live-identity gate self-check | `routes::session_authority_tests::anonymous_clears_the_gate_but_a_stranger_does_not` 1/1; `keel-host-demo --lib` 146 passed / 18 pre-existing failed |
| RF11 facade ingress (2026-12-05) | `cargo test -p keel --test facade_serving_plane_ingress` → 1 passed (`a_facade_only_application_serves_through_the_canonical_plane`) |

The authoritative current source fingerprint is recorded in the bundled KF00 JSON evidence report.

## Non-negotiable limits

This source snapshot has no Git metadata, Cargo, rustc or rustfmt. The Python tests and source guards do not compile Rust, run Rust tests or Clippy, execute SQL, start PostgreSQL/MySQL, test actual mTLS/HPKE over a listener, prove distributed crash recovery, qualify physical TPMs, or demonstrate live module activation without a rebuild.

The RF10 Rust changes now compile and their authored regression tests run green:
`cargo test -p keel-lifecycle --lib` → 30 passed, and
`cargo test -p keel-application-host --lib` → 10 passed (2026-12-03). Four of
the five process-level lanes are now executed as well:
`cargo test -p keel --test serve_shutdown_acceptance` → 3 passed (2026-12-04) —
a refused bind (unparsable and unbindable address) still tears every provider
down in reverse order, an external stop drains a real listener, answers
eight concurrent `/readyz` probes against the live registration, and closes the
port, and a clean stop whose provider teardown hook fails still surfaces
`application host shutdown failed` rather than masking it as success. Ctrl+C
itself and an axum post-bind serve error remain unexecuted; both drive the same
shutdown/teardown code the executed lanes cover. The
RF11 facade closure is likewise green on its unit tests, its declared-vs-compiled
execution profile is now bound (2026-12-04: `cargo test -p keel-command --lib`
→ 11 passed, `cargo test -p keel --lib` → 11 passed), its plan construction now
binds every route to one service entry with an agreeing profile
(2026-12-04: `cargo test -p keel-registry --lib` → 131 passed, including a
fix-reverted negative proof that fails with `left: Command, right: Read`), and
its ingress error/response wire contract is now closed and pinned
(2026-12-04: `cargo test -p runtime --lib --features http` → 21 passed,
including a fail-closed handler status whose reverted fix fails with
`left: 999, right: 500`), and
its real HTTP dispatch path is now executed: `cargo test -p runtime --test
rf11_manifest_to_http_dispatch --features http` → 3 passed (2026-12-03) — a
discovered manifest driven through plan, pinned bus and generation to a real
TCP response, plus two fail-closed bypass cases. Its deployed demo-host path is
now executed too (2026-12-04): `routing_edge_integration` → 8 passed,
`hot_reload` → 8 passed, `validation_edge_integration` → 6 passed,
`http_integration` → 86 passed / 18 failed with every failure an unrelated
pre-existing class. Executing them exposed and closed a real defect: every
`public = true` route answered 401, because the shared live-identity gate
demanded a stored principal row for the reserved anonymous id that nothing ever
seeds. The gate now exempts only that id's stored-identity arms (plane
invariants still enforced) and the demo harness seeds its dev principal row;
before the fix those suites were 0/8, 7/1 and 76/28 respectively. Existing KF20/KF21/KF22/KF23
CI workflows are source-verified, not GitHub-executed. Six KF02 warnings and 181
KF01 governance warnings remain.

**Release decision:** do not merge to production or claim RF08–RF18 complete on this evidence. RF15's serving-principal forging and expired/revoked-context gaps are closed in-process, but its live RLS/MySQL tenant lanes remain unexecuted; RF12–RF14 and RF16–RF17 still lack executable end-to-end proof, and RF12's remaining port has no consumer to wire into. The next required environment is a canonical Git checkout with pinned Rust 1.92.0, PostgreSQL 16, MySQL 8.0 and the native TPM/HPKE test dependencies used by the existing CI workflows.
