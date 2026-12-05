# RF17 — Compatibility and Migration Conformance

**Status:** compatibility machinery and versioned migrations exist; the full
upgrade matrix is not qualified. The supported-skew *window* is now actually
enforced at both ends (fixed 2026-12-05, below), but a checked-in conformance
matrix tested against real predecessor releases and supported database versions
still does not exist, and neither does live-DB fault injection — so RF17-001 and
RF17-002 stay open.

## Fixed 2026-12-05 — the supported-skew ceiling was not enforced

Two independent implementations of "is this candidate supported" both ignored the
upper bound of the rule they were given:

- `VersionMatrix::is_compatible` (`version_matrix.rs`) checked the major and the
  minimum minor but **not** `max_supported_version`, so a candidate above the
  declared ceiling returned `true`.
- `CompatibilityEngine::evaluate` (`compatibility_engine.rs`) checked the floor
  and downgrade protection but never compared against `max_supported_version`, so
  an over-ceiling candidate reached `FullyCompatible`.

That violates RF17's acceptance clause directly: *"No release advertises a
compatibility level that was not tested against its predecessor and supported
database versions."* A `FullyCompatible` verdict for a version above the ceiling
is exactly such an advertisement. Both now compare against the ceiling; the
engine refuses it as `BreakingChange` with "above the maximum supported".

The new file `crates/release/tests/release_conformance_window_tests.rs` pins:
an over-ceiling candidate is refused by **both** surfaces; a candidate exactly at
the ceiling is still supported (so the fix is not a blanket refusal); and the two
surfaces agree across the supported window in the upgrade direction. The last one
is the invariant that would have caught this drift when it was introduced — the
engine also refuses unapproved downgrades, which the matrix has no concept of, so
agreement is only defined at or above the active version and the test says so.
Negative proof: removing the matrix ceiling makes two of the three tests fail
(`matrix and engine disagree on 15.100.0`); restored. Executed:
`cargo test -p release` → **10 test binaries, all green**.

What this does **not** do: there is still no release conformance matrix binding
real binary/module/schema/migration/policy versions across a supported skew, and
no live PostgreSQL/MySQL fault injection for RF17-002. The window logic is now
correct and tested; the matrix built on top of it is not there.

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
