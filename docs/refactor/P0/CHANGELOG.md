# P0 Refactor Changelog

## P0 source increment 1

- Added RF01 source audit and current dependency blocker inventory.
- Added RF02 constitution v3 draft, eight proposed ADRs and missing-authority reference register.
- Added RF03 package disposition proposal for all 79 workspace members; proposals remain unapproved.
- Added RF04 kernel/foundation ownership map.
- Added RF05 runtime authority map and adversarial test matrix.
- Fixed RF06 facade builder module discovery and graph compilation.
- Added fail-closed application-root validation.
- Added four Rust facade regression tests and two registry symlink-escape regression tests.
- Routed filesystem discovery of module directories and route files through the existing `resolve_contained` boundary to reject external symlink/junction escapes.
- Deprecated `with_http()` and `with_observability()` as explicit compatibility no-ops; removed misleading unused boolean state.
- Updated handbook pages that previously claimed facade discovery was not wired.
- Added P0 static source contract guard and unit tests.
- Did not modify dependency allowlists, package membership, public facade package identity, database schema or KF13–KF23 implementation behavior.

## Validation status

Python static and unit tests pass as recorded in the accompanying execution report. Rust compilation and tests remain NOT RUN because the environment does not contain Cargo/rustc/rustfmt.


## P0 source increment 2 — KF01 edge review

- Reviewed all 22 original KF01 dependency blockers against manifests, source call sites and the existing topology class matrix.
- Reconciled 20 source-used and class-legal edges in `deps-policy.toml`, with per-edge evidence.
- Removed the unused direct `ring` dependency from `crates/release`; `keel-integrity` remains the crypto implementation boundary.
- Deliberately left `adapters -> keel-runtime-control` unallowlisted because it violates Adapters -> Application direction.
- Added RF07 edge register, boundary remediation requirements and static regression checks.
- At the end of increment 2, pre-Cargo KF01 still had 1 blocker and 181 governance warnings; the following increment removes that blocker by inversion.
- Rust/Cargo qualification remains NOT RUN because the toolchain is absent.


## P0 source increment 3 — KF23 persistence-port inversion

- Moved KF23 persistence-facing claim DTOs, peer identity lookup contract, audit/lifecycle DTOs, error vocabulary and persistence ports to `keel-contracts`.
- Kept successful-mTLS identity construction, capability signing/verification, HPKE execution and service orchestration in `keel-runtime-control`.
- Introduced a clearly non-authoritative `KeyAgentPeerScope` projection for the replay ledger; database adapters continue independently validating live durable trust/fence state.
- Removed `keel-runtime-control` from adapter optional dependencies and updated PostgreSQL/MySQL integration-test imports.
- Updated RF07 edge disposition to `REFACTORED_TO_FOUNDATION_CONTRACT`; no topology allowlist widening was used to resolve the forbidden edge.
- KF01 source preflight now reports 0 dependency blockers and 181 governance warnings; Rust/Cargo qualification is still NOT RUN.


## P0 source increment 4 — RF08–RF18 integration continuation

- Defined RF08–RF18 as new source-backed workstreams because the supplied source contained no authoritative definitions for those IDs.
- Generated RF08 package inventory for all 79 registered packages: dependencies, reverse consumers, source/test/migration inventory and explicit unapproved ownership/canonicality states.
- Corrected the inventory parser to resolve Cargo `package =` overrides in target-specific dependency tables.
- Fixed destructive duplicate service registration in `ServiceRegistry`: duplicate type checks happen before mutation.
- Integrated provider readiness before readiness publication, staged dynamic registration, dynamic phase regression refusal, reverse-order rollback and host teardown in the lifecycle path.
- Added a host-visible boot flag and updated `/readyz` plus `/_host/modules` to reflect shutdown; exposed a router-plus-host ownership transfer method and documented the consuming compatibility path's teardown limitation.
- Made optional-provider behavior documentation truthful: the current host does not yet implement optional failure degradation or dependency propagation.
- Added RF08–RF18 workstream records, cross-workstream acceptance matrix, expanded P0 contract checks and package-inventory parser tests.
- Corrected the handbook integration map's stale claim that facade manifest discovery is not wired.
- Static results: P0 guard 33/33; P0 unit tests 19/19; scripts/tests suite 147 passed; KF22 EK enrollment suite 11 passed; KF00 PASS; KF01 0 dependency blockers / 181 governance warnings; KF02 43/49 / 6 warnings.
- Rust formatting, compilation, Rust tests, live PostgreSQL/MySQL qualification and commit-bound CI evidence remain NOT RUN because the archive has no `.git` metadata and this environment lacks Cargo/rustc/rustfmt.
