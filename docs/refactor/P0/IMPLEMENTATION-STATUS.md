# P0 Implementation Status

## Source changes applied

### RF06 — Public facade module discovery

Files changed:

- `framework/keel/src/builder.rs`
- `framework/keel/src/lib.rs`
- `platform/keel-registry/src/discovery.rs`

Behavior change:

- The builder's internal root field is now `application_root`, defaulting to `.`.
- `discover_modules(path)` now explicitly configures the application root; the root contains any `modules/`, `applications/`, `packages.toml` and `routes/` inputs.
- `prepare()` rejects a missing/non-directory root.
- `prepare()` calls `keel_registry::discover_manifests`.
- Registry directory and route-file scans now use `resolve_contained` so external symlink/junction escapes are refused before reads. The existing check-then-open design is not race-free if an untrusted actor can mutate the application tree concurrently; production roots must be immutable/operator-controlled until a descriptor-relative no-follow open strategy is qualified.
- `prepare()` compiles the discovered manifests with `PlatformGraph::compile`.
- Discovery and graph violations return validation errors instead of booting an empty graph.
- The resulting canonical `ApplicationPlan` is attached to `ApplicationHost` before provider boot.

Regression tests added in `framework/keel/src/lib.rs`:

1. Valid module is discovered and appears in the plan with exact version.
2. Missing application root refuses preparation.
3. Malformed TOML refuses preparation.
4. Conflicting duplicate module declarations refuse preparation.

## Final source-level verification

- P0 architecture guard: 28/28 checks PASS after RF07 inversion.
- P0 guard unit tests: 14/14 PASS; KF01 guard tests: 28/28 PASS.
- Full Python test suite: 124/124 non-installer tests plus 18/18 installer-signature tests; **142 tests passed** across two groups.
- KF00 on final working tree: PASS, 0 blockers, 3 environment/provenance warnings.
- KF01 at RF01 intake: BLOCKED, 22 dependency-policy blockers and 181 governance warnings.
- KF01 after RF07 source review and KF23 port inversion: REVIEW_REQUIRED, 0 dependency blockers and 181 governance warnings; see `RF07/README.md`.
- KF02 on final working tree: 43/49 checks passed, 0 blockers, 6 warnings; status REVIEW_REQUIRED.
- Final KF00 source fingerprint and machine-readable KF00/KF01/KF02/P0 reports are included in the external evidence bundle.

The Python test groups were run separately because the installer-signature group takes longer to complete; both groups completed successfully (124 + 18 = 142). Rust tests remain unexecuted.

## Not performed / not claimed

- Rust formatting, compilation, Cargo metadata, Clippy or Rust test execution: Cargo/rustc/rustfmt are absent.
- Rust regression tests for the new contract-scope behavior and affected runtime-control/adapter modules: authored but not executed because Cargo/rustc are unavailable.
- Git diff/commit evidence: source archive has no `.git` metadata.
- Formal architecture ratification: requires authorized maintainers.
- Package deletion/merge: none performed.
- RF07 dependency allowlist updates: 20 source-reviewed edges reconciled; one unused direct dependency removed; the one forbidden internal edge was eliminated through a downward contract inversion. No class-matrix widening was performed.
- Kernel, runtime, control-plane or database semantic migration: not performed; their ownership decisions are prepared as proposals only.

## Next required execution in canonical checkout

1. Apply/compare this patch against the canonical Git branch.
2. Run `cargo metadata --locked --format-version 1`.
3. Run `cargo fmt --all -- --check`.
4. Run targeted facade tests and then `cargo test -p keel --locked`.
5. Run the full workspace feature matrix and conformance suite.
6. Re-run KF00/KF01/KF02 and the P0 source guard.
7. Review the 79 ownership rows with named maintainers; the 22 intake dependency edges now have explicit technical dispositions in RF07.
8. Ratify RF02 ADRs through the project's authorized decision process.


## RF07 — KF01 dependency edge review and KF23 port inversion

- Reviewed all 22 original KF01 dependency blockers against manifests, source call sites and the existing topology class matrix.
- Reconciled 20 source-used, class-legal edges; removed one unused direct `ring` dependency.
- Removed the forbidden `adapters -> keel-runtime-control` edge by extracting KF23 persistence DTOs, errors and ports into `keel-contracts`.
- Kept mTLS authentication, authenticated-peer construction, signed-capability verification, HPKE execution and service orchestration in `keel-runtime-control`.
- Introduced `KeyAgentPeerScope` as a non-authoritative identifier projection for the replay ledger. Database adapters still independently validate durable current identity, certificate, grant, generation and fencing state. The adapter port is not an authentication boundary and remains intended to be invoked only by runtime-control after authentication.
- Updated PostgreSQL/MySQL adapter sources and integration-test imports; removed the optional application dependency from `crates/adapters`.
- Pre-Cargo KF01 now reports **0 dependency blockers and 181 governance warnings**. Rust compilation, all feature variants, SQL integration and the Rust topology analyzer remain unqualified.


## RF08–RF18 continuation status

The continuation is defined in `RF08-RF18-INTEGRATION-PLAN.md`; the source archive had no authoritative RF08–RF18 definitions. Detailed records exist under `RF08/` … `RF18/`, with test scenarios in `RF08-RF18-ACCEPTANCE-MATRIX.csv`.

### Applied source work

- RF08: `scripts/p0_package_evidence.py` and its JSON/CSV outputs inventory all 79 registered package rows, 930 Rust source files, 222 package-level Rust test files and 3,894 test attributes. The inventory reports 79 unassigned owners and 79 unassessed canonicality decisions; no approvals were inferred.
- RF10: `platform/keel-lifecycle` now calls readiness hooks before Ready/freeze, stages dynamic provider registrations, rolls back and shuts down providers in reverse started order, refuses late phase regression, rejects duplicate module discovery, and preserves the original typed service after duplicate registration. `platform/keel-application-host` exposes explicit async shutdown, observable boot state and router-plus-host transfer. `framework/keel` keeps the host alive through serve/graceful-shutdown and calls teardown afterwards.
- Documentation: handbook §24.1 now distinguishes manifest/plan discovery from executable no-rebuild artifact loading.

### Qualification snapshot

- P0 source contract guard: 37/37 PASS.
- P0 contract unit tests: 19/19 PASS.
- `python -m unittest discover -s scripts/tests -p 'test_*.py' -v`: 147/147 PASS.
- `python -m unittest discover -s scripts -p 'test_kf22_tpm2_ek_enroll.py' -v`: 11/11 PASS.
- KF00: PASS, 0 blockers, 3 warnings (no Git metadata, Cargo or rustc).
- KF01: 0 dependency blockers, 181 governance warnings; REVIEW_REQUIRED.
- KF02: 43/49 checks, 0 blockers, 6 warnings; REVIEW_REQUIRED.

### Not closed by this increment

RF09 remains a boundary map, not type convergence. RF11 lacks graph-generated executable dispatch. RF12 lacks signed executable handler-byte attestation. RF13 lacks crash-atomic multi-store recovery qualification. RF14 lacks live PostgreSQL/MySQL transaction tests. RF15 has a critical forgeable `VerifiedPrincipal` construction gap. RF16 does not yet prove no-rebuild module artifact loading. RF17 lacks complete cross-version schema/API/ABI upgrade qualification. RF18 workflows exist but no commit-bound pipeline was run here. RF10 optional-provider degradation/dependency semantics also remain unimplemented.

**No Rust result is claimed.** The new Rust tests are authored but uncompiled and unexecuted. No production readiness or full RF08–RF18 completion is claimed.


### RF08/RF18 follow-up hardening

- RF08 dependency inventory parser: corrected traversal to inspect only Cargo package-level and target-specific dependency tables; resolves inherited `[workspace.dependencies]` aliases and `package =` overrides; ignores arbitrary package metadata. Five dedicated parser unit tests pass. Current inventory: 79 package rows/manifests, 930 Rust source files, 222 Rust test files and 3,894 Rust test attributes. The count is source/test-attribute inventory, not coverage.
- RF18: added the `p0-refactor-continuation` job to `.github/workflows/kf00-integrity.yml`; it runs the RF01–RF18 static guard, focused RF08/P0 tests, Python syntax validation and uploads the JSON guard report. The workflow has been parsed locally but has not run on GitHub Actions.
- Final static snapshot after these changes: KF00 PASS (79 workspace members, 100 manifests, 0 blockers, 3 environment/provenance warnings); KF01 REVIEW_REQUIRED (721 edges, 0 blockers, 181 governance warnings); KF02 REVIEW_REQUIRED (43/49 checks, 0 blockers, 6 warnings); P0 guard PASS (37/37).
- The earlier broad suite run of 147 tests passed before the five new RF08 parser tests were added. The five new parser tests pass independently. A subsequent combined discovery rerun exceeded the local 120-second command limit while executing the existing KF15 release-guard tests; that run is not counted as a pass. Rust tests/compilation remain unavailable.


### RF08–RF18 continuation verification — latest snapshot

- Regenerated RF08 inventory: 79 packages/manifests, 930 Rust source files, 222 package-level Rust test files, 3,894 test attributes. Inventory counts do not establish test coverage.
- P0 source guard: **37/37 PASS**.
- Focused Python regressions: **134/134 PASS** (P0 inventory/contract, KF00/KF01/KF02 and the five KF23 test modules). This is a focused selection; the full repository suite was not completed in this run.
- KF18–KF23 static source guards: **17/17, 48/48, 41/41, 46/46, 83/83; KF23 PASS** respectively. KF19–KF23 guard/test updates follow the actual current contracts and feature names; they do not add dependency-policy exceptions.
- KF00 final fingerprint is recorded in the bundled JSON evidence report; 79 workspace members, 100 manifests, 0 blockers, 3 warnings.
- KF01: 721 edges, 0 dependency blockers, 181 governance warnings; REVIEW_REQUIRED.
- KF02: 43/49 checks, 0 blockers, 6 warnings; REVIEW_REQUIRED.

No Rust compiler, formatter, Cargo, Git metadata or live database service was available. The RF10/RF11 Rust changes remain uncompiled; the Postgres/MySQL migration and transaction tests are authored but not executed in this environment. RF09, RF11 framework-wide router generation, RF12 executable-byte attestation, RF13 crash consistency, RF14 live dual-DB transactions, RF15 unforgeable principal, RF16 no-rebuild artifact activation and RF17 cross-version compatibility are **not closed**. RF10 optional-provider degradation semantics are also open. This tranche is not production-qualified or end-to-end complete.
