# KELSON documentation completion report

**Snapshot:** 28 November 2026  
**Scope:** whole checked-out KELSON/KEEL repository  
**Purpose:** describe how the project is structured, how its parts connect, how developers and operators use it, and which capabilities are implemented versus incomplete or unqualified.

## Deliverables

The handbook contains 24 subject chapters plus this completion report and its navigation index. It is supported by a source-derived catalogue of all 79 declared Cargo workspace members. The chapters cover:

1. Project purpose, terminology and maturity vocabulary.
2. Architecture, planes, lifecycle and end-to-end data flow.
3. Repository layout, ownership sources and source-of-truth hierarchy.
4. Environment setup, preflight and developer quickstart.
5. Application construction, boot, configuration and provider composition.
6. Requests, commands, queries, transactions, jobs, events, workflows and sagas.
7. Identity, authentication, authorization, scope, ownership, tenancy and elevation.
8. Data contracts, PostgreSQL, MySQL, Redis, storage, search and external adapters.
9. HTTP admission, API boundaries, validation, views and realtime presentation.
10. Modules, manifests, extension resolution, WASM guest/host boundaries and ABI.
11. AI clients, agents, tools, MCP and safe operation execution.
12. Control-plane state, runtime generations, activation/fencing and no-rebuild claims.
13. Build, release manifests, signatures, provenance, SBOM and deployment integrity.
14. Local/test/production operations, health, rollout, recovery and rollback.
15. Threat model, trust boundaries, secrets, cryptography and failure containment.
16. Unit/integration/conformance/security/chaos/performance qualification.
17. CLI and repeatable engineering workflows.
18. KF00–KF23 milestone map and current acceptance posture.
19. Configuration surfaces and precedence.
20. Manifest-derived package catalogue with responsibility, policy class, features, exports and direct internal dependencies.
21. KF23 encrypted artifacts, key-agent protocol, database-backed mTLS identity and known blockers.
22. User roles, application/developer/operator journeys and responsibilities.
23. Glossary, troubleshooting and common failure diagnosis.
24. Subsystem integration map tying the major paths together.

## How to navigate

Start at `README.md` in this directory. Choose a role-based reading path, then use the subsystem integration map to trace a feature across package boundaries. The package catalogue is generated from current manifests; focused architecture specifications, engineering reports, database migrations and runbooks remain the deeper authorities for their respective details.

For source changes, update the relevant chapter and the package catalogue where manifests, dependencies, feature flags or exports change. Keep implementation status separate from qualification status. A checked-in trait or interface is not a concrete provider; a source test is not a live integration test; a CI workflow is not a passing CI run.

## Repository snapshot and evidence

The current source inventory identifies 79 workspace members and 100 parseable non-template Cargo manifests. The package catalogue generator is `scripts/generate_handbook_package_catalog.py`; running it again produced a byte-identical catalogue in this documentation pass.

The repository-integrity audit (KF-00) was rerun after the documentation changes and passed with zero blockers. It reported three environment warnings: no Git metadata was available to bind results to a commit, Cargo was unavailable, and rustc was unavailable.

The architecture-governance audit (KF-01) was rerun and remains blocked with 22 blockers and 181 warnings. The blockers are unreviewed dependency-policy edges; warnings include unassessed package canonicality, pending exceptions/decisions and unassigned owners. This is a real project governance issue, not a documentation defect. The handbook points to the relevant report and does not claim architecture approval.

Markdown validation checked the root README, facade README and handbook chapters for local links and balanced fenced code blocks. All checked links resolved and all fences were balanced. The handbook index links every numbered chapter. No Cargo manifest, lockfile, workspace member, source implementation or KF milestone was changed as part of this documentation-only pass.

## Important limits

This is a comprehensive repository-level handbook, not a substitute for generated, compiler-verified API reference or a product-specific end-user guide. Rustdoc was not generated because Cargo/rustc are unavailable. Documentation describes actual code and tests where inspectable, but it cannot prove compilation or runtime operation.

The source checkout still has major qualification boundaries, including the KF-01 governance blockers, absent local Rust toolchain, unexecuted live PostgreSQL/MySQL qualification, application builder/module-discovery integration limits, unfinished tenant-consumer migrations, worker bootstrap gaps, and KF23's missing concrete RFC 9180 HPKE provider and protected HSM/TEE key custody. Startup/hot-activation, no-rebuild, fleet trust and production deployment claims remain conditional on their specific acceptance evidence. Consult the relevant chapters and current KF reports before enabling these paths in production.

## Regeneration and review checklist

- Run `python scripts/generate_handbook_package_catalog.py` after workspace manifest or export changes.
- Run `python scripts/kf00_repo_audit.py --report target/kf00/repository-audit.json` before Cargo.
- Run `python scripts/kf01_architecture_guard.py --report target/kf01/architecture-report.json --dot target/kf01/dependency-graph.dot`; resolve its findings through reviewed ownership/ADR decisions rather than suppressing them.
- Run the pinned Rust format/check/test/Clippy/doc commands only after the governance and toolchain prerequisites are satisfied.
- Execute live database, multi-replica, HSM/TPM, network, chaos and load qualification for the relevant subsystems; record unexecuted gates as `NOT_RUN`.
- Recheck local links, code examples, configuration keys and feature-gate names whenever their source contracts change.
