# KELSON RF08–RF18 — Integrated Architecture and Runtime Continuation

**Status:** implementation tranche in progress; workstream definitions are newly proposed for this source snapshot. They are not pre-existing ratified requirements.  
**Basis:** `KELSON_P0_OneShot_Bundle.zip`, source tree `kelson_kf23_work`; no Git metadata or Rust toolchain is available in this execution environment.

## Why this tranche exists

The uploaded source contains RF01–RF07 material only. It does not define RF08–RF18. To continue without fabricating history, these workstreams are defined here as a source-backed continuation of the actual unresolved architecture seams. The definitions preserve the user's target: one public framework facade, a monolithic-by-default application, and private internal package boundaries where they enforce ownership, security, runtime isolation or persistence contracts.

## Workstream register

| ID | Proposed workstream | Source-backed objective | Current status |
|---|---|---|---|
| RF08 | Package authority and consumer evidence | Inventory every workspace package, manifest, dependency, reverse consumer, source/test/migration footprint; keep owner and canonicality approvals separate | Evidence inventory generated; all 79 owner/canonicality decisions still open |
| RF09 | Kernel and foundation contract convergence | Reconcile identity, lifecycle, errors, clocks and deadlines without conflating monotonic and wall-clock time | Boundary map prepared; multiple lifecycle/time representations remain |
| RF10 | Host lifecycle and provider integration | Make provider boot/readiness/rollback/dynamic registration/shutdown coherent across the facade and HTTP host | Source fixes applied; Rust compilation/runtime tests not run |
| RF11 | Application plan to executable request path | Connect manifest/graph/plan operations and routes to actual operation/handler execution | Partial: demo boot now validates final graph operations against its assembled CommandBus before plan publication, and the facade closure binds execution profile and module version per handler; a universal facade router remains open |
| RF12 | Serving generation and executable bundle | Preserve generation-pinned routes, handlers, identity, policy and request lifetime through hot activation | Serving-plane closure exists; executable artifact attestation remains incomplete |
| RF13 | Control-plane activation and recovery | Make durable intent, epoch/fence, serving publication, readiness and crash recovery agree | In-process bridge exists; stores are not one crash-atomic transaction |
| RF14 | Persistence, transactions and event delivery | Prove transaction boundaries, outbox/inbox idempotency, migrations and PostgreSQL/MySQL equivalence | Contracts, adapters and migrations exist; live DB qualification not run |
| RF15 | Identity, tenant and policy enforcement | Carry verified identity to operation and storage boundaries without forgeable trust projections | Context attestation exists; serving `VerifiedPrincipal` remains publicly constructible |
| RF16 | Facade and no-rebuild module integration | Make one framework entry point discover, validate, load, activate and dispatch modules without rebuilding host binaries | Manifest discovery and plan compilation wired; executable no-rebuild loading remains open |
| RF17 | Compatibility and migration conformance | Establish API/schema/ABI/migration compatibility and rollback evidence across upgrades | Compatibility engine and migrations exist; full cross-version matrix not run |
| RF18 | CI, qualification and release operations | Turn the contracts into repeatable Rust, DB, security, chaos and rollout release gates | KF workflows exist; local Rust qualification unavailable; evidence still commit-bound |

## Integration rules

1. A package inventory is not an ownership decision. No owner or canonical disposition is inferred from path, dependency direction or proposed architecture.
2. No crate is merged or deleted solely to make the tree smaller. The public facade is singular; internal capability packages can remain distinct.
3. A module manifest and canonical ApplicationPlan are not executable code. Loading, handler closure, artifact integrity and generation pinning are separate acceptance gates.
4. A content-derived generation identity does not attest executable handler bytes unless a signed artifact digest is explicitly included and verified.
5. In-process serialization is not a distributed transaction. Control journal, database state and serving pointer require crash-recovery proofs.
6. PostgreSQL and MySQL are separate implementations. Shared SQL shape or unit tests do not establish behavioral parity.
7. Verified identity must be unforgeable at the serving boundary. A public data struct or caller assertion is not authentication evidence.
8. No compile, runtime, database, load, chaos, TPM, hardware or deployment qualification is claimed without execution evidence bound to a source commit.

## Current verified source facts

- Workspace: 79 member packages, 100 Cargo manifests parsed by the static repository audit.
- RF08 inventory: 79 registered packages and manifests; 930 Rust source files, 222 Rust test files, 3,894 Rust test attributes; 55 packages have no `tests/` Rust files.
- Package authority: 79 owners unassigned and 79 canonicality decisions unassessed.
- KF01: 721 dependency edges, 339 internal and 382 external; zero dependency blockers, 181 governance warnings.
- KF02: 43/49 source checks pass, six warnings, no blockers; status remains REVIEW_REQUIRED.
- KF00: PASS, zero blockers, three provenance/toolchain warnings; current archive has no `.git`, Cargo or rustc.
- RF10 changes in this tranche: duplicate service registrations are non-destructive; dynamic registration refuses phase regression; provider readiness is invoked before ready publication; rollback/shutdown run in reverse started order; host readiness becomes false after host shutdown.
- RF08 parser hardening: five unit tests cover direct target-specific aliases, inherited workspace aliases, optional target build dependencies and rejection of dependency-like metadata false positives.
- RF11 integration: pre-boot `ApplicationPlan` is injected into the lifecycle service registry before provider initialization; `CommandBus::from_declared_operations` enforces exact declared-operation/handler closure; the post-provider graph boot in `keel-host-demo` now validates the live handler bus against `ApplicationPlan.services` before publishing the plan; duplicate handler registration no longer replaces the current handler.
- RF18 CI wiring: `kf00-integrity.yml` now has a dedicated P0 continuation job for the RF01–RF18 source guard, focused Python regression tests, syntax validation and uploaded guard evidence.

## Release status

RF08 evidence inventory and parser hardening, RF10 source corrections, RF11 plan-to-provider/command-registry seams plus demo boot closure validation, and RF18 static CI wiring are implemented in this increment. RF09 is a boundary analysis, not convergence. RF11 route-to-handler HTTP composition and RF12–RF17 remain open workstreams with explicit source maps and acceptance requirements; RF18's new job is authored but has not been executed by GitHub Actions. The entire RF08–RF18 tranche must not be reported as complete until the missing executable integrations, governance approvals, Rust builds, live database tests, cross-process recovery and production release evidence pass.


## Latest continuation verification (2026-11-28)

- RF08 package evidence was regenerated from the working tree: 79 packages/manifests, 930 Rust source files, 222 package `tests/` Rust files and 3,894 `#[test]` / `#[tokio::test]` attributes. Ownership and canonicality remain unapproved for all 79 packages.
- P0 source guard: 37/37 PASS.
- Focused Python regression run: 134/134 PASS across P0 inventory/contract checks, KF00/KF01/KF02 tests and all five KF23 regression modules. This is a bounded test selection, not the full repository test suite.
- Native source guards: KF18 17/17, KF19 48/48, KF20 41/41, KF21 46/46, KF22 83/83 and KF23 PASS. The KF23 source guard additionally confirms the Cargo manifest count (102) and locked package/version tuple count (475) are unchanged versus the RF07 baseline.
- KF00 final audit: PASS, 79 workspace members, 100 parsed manifests, 0 blockers, 3 environment/provenance warnings; the source fingerprint is recorded in the final KF00 evidence report.
- KF01 final audit: REVIEW_REQUIRED, 721 edges (339 internal / 382 external), 0 dependency blockers, 181 governance warnings.
- KF02 final audit: REVIEW_REQUIRED, 43/49 checks, 0 blockers, 6 warnings.
- Python syntax compilation passed for the changed guards, inventory tool and focused tests.

The local archive still has no `.git`, Cargo, rustc or rustfmt. Therefore no `cargo metadata`, Rust format, Rust compilation, Clippy, Rust unit/integration tests, GitHub Actions execution, PostgreSQL/MySQL migration/test execution, multi-process crash testing, TPM/swtpm execution or hardware qualification is claimed.
