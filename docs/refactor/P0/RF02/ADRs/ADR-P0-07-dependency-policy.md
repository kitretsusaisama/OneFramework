# ADR-P0-07 — Exact Dependency Policy Reconciliation

- Status: PROPOSED / NOT RATIFIED
- Decision owners: UNASSIGNED

## Proposed decision

Every direct dependency edge is either in the exact `deps-policy.toml` allowlist or removed through a tested migration. The 22 current KF01 findings remain blockers. Adding an edge to an allowlist is an architecture decision, not a way to silence a tool. Optional-feature and target-specific dependencies must be evaluated explicitly.

## Acceptance

KF01 has zero unreviewed direct edges; the Rust topology analyzer agrees with the pre-Cargo scan; no class-matrix rule is weakened; all exceptions have owners, expiry, ADR and removal tests.
