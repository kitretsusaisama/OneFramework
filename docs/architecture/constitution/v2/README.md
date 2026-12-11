# EGHIL Architecture Constitution v2 (KF-01)

**Status:** DRAFT / NOT RATIFIED  
**Policy ID:** `EGHIL-ARCH-CONSTITUTION-2`  
**Implementation phase:** KF-01  
**Evidence principle:** source-derived facts are distinguished from proposals and approvals.

This directory is the package-governance and architecture-constitution workspace. It is not a claim that the architecture board has approved every package owner, canonical implementation, or dependency exception.

## Authority hierarchy

| Concern | Authority | What it controls |
|---|---|---|
| Workspace membership | Root `Cargo.toml` | Declared Cargo workspace members and exclusions |
| Exact direct dependency allowlist | `deps-policy.toml` | Per-package allowed internal and external direct dependencies |
| Topology class matrix | `automation/eghil-analyzer/src/lib.rs` | Which dependency classes may depend on which other classes |
| Public API records | `platform/eghil-contracts/api-registry.toml` | Registered public API identifiers and metadata |
| Human package ownership/disposition | `package-ownership.csv` | Proposed domain, accountable owner, canonicality and disposition decisions |
| Historical finding disposition | `finding-disposition.csv` | Revalidation and board decision for P00/P02 findings |
| Transitional edge lifecycle | `transitional-edge-register.csv` | Owner, approval, expiry and removal evidence for legacy dependency edges |
| Pre-Cargo governance audit | `scripts/kf01_architecture_guard.py` | Cross-checks source and governance records; does not replace Cargo or Rust analyzer |
| Rust topology analysis | `automation/eghil-analyzer` | Executable topology-class policy analysis |

A generated report, graph, CSV row, comment, or historical `PASSED` label is evidence input, not a substitute for source or approval.

## Run locally

From repository root, using Python 3.11 or later:

```bash
python scripts/kf01_architecture_guard.py \
  --report target/kf01/architecture-report.json \
  --dot target/kf01/dependency-graph.dot
python -m unittest discover -s scripts/tests -v
```

The guard can be run before Cargo. It validates package registry coverage, manifest and policy reconciliation, shipped dependency allowlists, missing local dependency targets, dependency cycles, historical finding coverage, transitional edge coverage, and emits machine-readable findings plus a DOT graph.

After KF-00 workspace closure, run Cargo's source-of-truth checks and the Rust analyzer/conformance tests. The Python guard is supplemental; it does not resolve Cargo features, target-specific dependency activation, proc-macro expansions, build scripts, or runtime behavior.

## Current source-derived baseline

The initial KF-01 audit of the uploaded source found:

- 79 declared workspace members;
- 78 present member manifests;
- 20 explicit workspace exclusions;
- 79 `deps-policy.toml` package entries;
- 669 direct dependency entries: 320 internal and 349 external;
- no unlisted shipped dependency edge in the scanned manifest graph;
- no cycle in the scanned shipped internal dependency graph;
- zero package manifests outside both `workspace.members` and `workspace.exclude` in the static scan;
- two blocking findings for the absent `crates/build` source and `xtask`'s unresolved local dependency target;
- zero approved accountable-owner assignments, zero approved canonicality decisions, seven pending historical finding decisions, and 16 pending transitional edge approvals.

These counts are a source snapshot, not Cargo metadata or a compilation result. They must be regenerated whenever manifests or policy change.

## Package registry semantics

`proposed_ownership_domain` is a provisional grouping inferred from the source topology class. It does not assign a human owner. The following remain explicitly unapproved until recorded through review:

- `accountable_owner = UNASSIGNED`;
- `canonicality = NOT_ASSESSED`;
- `target_disposition = REVIEW_REQUIRED`;
- `decision_record = PENDING_KF01_REVIEW`.

A package must have exactly one row. The registry must agree with the actual Cargo package name, member path and topology class. A missing member manifest remains visible as a row, not omitted from the inventory.

## Decision workflow

1. Re-run source inventory and the pre-Cargo guard.
2. Inspect the complete package API, dependency consumers, tests, examples and release usage.
3. Propose the capability owner and package disposition; identify implementation authority separately from public facade.
4. Record the accountable owner and reviewers only when an authorized human has accepted responsibility.
5. Approve or reject the ADR and update the relevant registry rows in the same reviewed change.
6. For a transitional dependency, require an owner, approval reference, expiry phase, removal criteria and evidence before changing its state to approved.
7. Enforce the resulting policy in CI and retain the generated report and graph as artifacts.

## Related documents

- `ARCHITECTURE_CONSTITUTION.md` — architecture invariants and target views.
- `architecture-policy.toml` — machine-readable enforcement settings.
- `ADRs/` — proposed architecture decisions; all remain draft until ratified.
- `package-ownership.csv` — source-derived package inventory plus unapproved ownership fields.
- `finding-disposition.csv` — P00/P02 issue mapping and proposed treatment.
- `transitional-edge-register.csv` — 16 historical adapter-to-platform edges.
- `target/kf01/dependency-graph.dot` — generated source-derived shipped dependency graph (build artifact; not a policy source).
