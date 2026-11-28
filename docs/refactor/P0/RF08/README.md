# RF08 — Package Authority and Consumer Evidence

**Status:** inventory generated; package decisions not approved.

## Objective

Make every package disposition reviewable from concrete evidence rather than package names, directory structure or top-level diagrams. The inventory joins the constitution ownership register to the actual workspace manifests and records dependencies, reverse internal consumers, source files, test files, test attributes, public-declaration-line proxies, SQL migration files and README presence.

## Current generated evidence

- `PACKAGE-EVIDENCE.json` — machine-readable source inventory.
- `PACKAGE-EVIDENCE.csv` — one row per registered package.
- Generator: `scripts/p0_package_evidence.py`.
- 79 package rows and 79 package manifests.
- 930 Rust source files, 222 `tests/` Rust files, 3,894 `#[test]` / `#[tokio::test]` attributes (latest regenerated snapshot, 2026-11-28).
- 55 packages have no Rust files under a package-level `tests/` directory. This is not proof that those packages have no tests; inline unit tests are counted separately.
- 79 owner assignments remain unassigned; 79 canonicality decisions remain unassessed.

## Inventory semantics and limits

The consumer graph counts declared Cargo package dependencies, not dynamic runtime loading or source-level calls. Public API lines are a regex-based inventory proxy, not a compiler-generated API surface. A test attribute count is not coverage or proof that tests pass. Migration counts are path-based SQL file counts, not proof that migrations are paired, reversible or applied successfully. Target-specific dependency aliases are resolved where Cargo `package =` overrides are present.

## Required next review

For every row, the accountable maintainer must attach: ownership approval, canonical/facade/adapter/bridge disposition, API consumers, migration ownership, feature/target constraints, runtime registration role, security authority owned, and retirement/migration plan. Record approvals in the governed ownership register; do not edit the inventory to manufacture approval.

## Acceptance

- Every package maps to one approved accountable owner.
- Every package has one approved canonical disposition or an approved time-bounded exception.
- Every internal edge has a documented contract rationale and consumer evidence.
- Every migration has an owning package, upgrade and rollback strategy, and adapter applicability.
- The inventory is regenerated from the commit being reviewed and its digest is attached to the review record.


## RF08 parser hardening increment

The inventory parser now reads dependency declarations only from package-level Cargo dependency tables and the direct target-specific dependency tables. It deliberately does not recurse through arbitrary package metadata. Workspace-inherited aliases are resolved using the root manifest's `[workspace.dependencies]` mapping, including `package =` overrides. Five focused Python tests cover target overrides, optional target build dependencies, normal aliases, inherited workspace aliases, and metadata false-positive rejection. These tests qualify the Python inventory parser only; they do not replace Cargo's authoritative dependency graph.
