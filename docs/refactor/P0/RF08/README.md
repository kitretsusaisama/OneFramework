# RF08 — Package Authority and Consumer Evidence

**Status:** inventory generated and its governance-state preservation is now
tested (RF08-003); the package *decisions* are still not approved — 79 of 79
owners remain `UNASSIGNED` and 79 canonicality judgements `NOT_ASSESSED` in the
register. That the inventory reports them honestly is proven; that they have
been made is not, and cannot be by code.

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

## RF08-003 — the inventory cannot manufacture approval (tested 2026-12-05)

Row RF08-003's property is *"inventory preserves unassigned and unassessed
states"* — the generator's docstring promises it "deliberately does not assign
owners or approve package dispositions", but only the five dependency-parser
tests existed, and none covered that promise. The risky bug is silent: a mapping
that defaulted an absent column to `APPROVED` would make an unreviewed tree look
governed.

`scripts/tests/test_p0_package_evidence.py::PackageEvidenceGovernanceStateTests`
now pins both directions, each from a synthetic register:

1. An all-`UNASSIGNED`/`NOT_APPROVED`/`NOT_ASSESSED` register is reported
   verbatim, and the roll-up counters read 1 each — an unreviewed package cannot
   disappear from the "needs a decision" count.
2. An `APPROVED`/`CANONICAL` row is reported verbatim, so the guard is not a
   blanket hard-code of the open states in the other direction.

Negative proof run: hard-coding `owner_approval_state` to `"APPROVED"` in
`build_inventory` fails test 1 with `'APPROVED' != 'NOT_APPROVED'`, then the
mapping was restored. Executed: `python -m unittest discover -s scripts/tests -p
test_p0_package_evidence.py` → **7 passed** (5 parser + 2 governance), and the
real generator still reports `79 packages, 79 manifests; Owners unassigned: 79;
canonicality unassessed: 79`.

What this does **not** do: it does not approve a single package. The "Required
next review" below still needs 79 accountable-owner decisions and 79 canonicality
judgements from maintainers. RF08-003 was `OPEN_GOVERNANCE` because nobody had
proven the *state preservation*; it is now `PASS_PYTHON` on that property, with
the governance decisions themselves still explicitly open.
