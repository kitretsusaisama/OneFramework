# RF17 — Compatibility and Migration Conformance

**Status:** compatibility machinery and versioned migrations exist; the full upgrade matrix is not qualified.

## Current evidence

- `crates/release/tests/compatibility_engine_tests.rs` exercises compatibility engine behavior.
- `crates/release` owns release compatibility concepts.
- `database/migrations/` contains sequential and KF-specific SQL migrations, with some explicit down migrations and adapter-specific migration infrastructure elsewhere in the tree.
- The canonical ApplicationPlan has a schema token and rejects unknown fields; module ABI is explicit.

## Required matrix

Compatibility must cover: public Rust API/semver, serialized DTOs, ApplicationPlan schema, module ABI, plugin ABI, database schema versions, event payload versions, job/workflow checkpoints, key/credential formats, configuration and secret rotation, migration up/down, and mixed-version fleet operation.

## Required implementation

1. Capture release manifests that bind binaries, modules, schemas, migrations, policy bundles and SBOM/provenance.
2. Add old-version reader/new-version writer and mixed-fleet tests where rolling upgrade requires them.
3. Add migration expand/contract phases; do not drop columns or indexes while old code may still read them.
4. Validate downgrade only where reversible; otherwise specify tested restore/forward-fix recovery.
5. Test checkpoints, jobs and durable inbox rows across version changes.
6. Define minimum supported skew and enforce it during activation admission.

## Acceptance

Every supported upgrade path has preflight, backup, migration lock, compatibility check, health gate, rollback/forward-fix and post-upgrade verification. No release advertises a compatibility level that was not tested against its predecessor and supported database versions.
