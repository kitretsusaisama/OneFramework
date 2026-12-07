# RF02 — Missing Governance Authority References

The extracted archive contains no `AGENTS.md` and no standalone ADR-0052 file, while source comments and tooling refer to both.

## Observed references

- Root `Cargo.toml` previously cited `AGENTS.md` for package ordering/review. Those root-manifest references have been removed in P0; the manifest now describes umbrella crates as intended integration groupings, not approved package dispositions.
- `xtask/src/zero_build_trace.rs` still cites `AGENTS.md §2.3`.
- Root manifest, `deps-policy.toml`, `xtask` and facade comments cite ADR-0052 sections/decisions.
- `docs/decisions/` contains only `.gitkeep`; no ADR-0052 source document is present in the archive.

## Required resolution

1. Retrieve the original approved `AGENTS.md` and ADR-0052 from the canonical repository/history, if they exist.
2. Verify the cited sections and decision text against source history.
3. If either authority was never approved or cannot be recovered, create a new ADR that explicitly supersedes the unsupported references; do not fabricate a historical approval.
4. Update every reference and CI check in one reviewed change.

## Status

OPEN / BLOCKING FOR FORMAL RATIFICATION. P0 does not recreate or self-ratify missing governance documents.
