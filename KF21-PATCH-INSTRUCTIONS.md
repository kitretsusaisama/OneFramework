# KF21 Incremental Patch Instructions

Baseline archive: `KELSON_KF20_PRODUCTION_QUALIFICATION_AND_FLEET_TRUST.zip`.

1. Extract the baseline into a clean working directory.
2. Extract `KELSON_KF21_INCREMENTAL_PATCH.zip` at the workspace root, preserving relative paths and overwriting modified files.
3. Verify the installed source with `sha256sum -c KF21-SHA256-MANIFEST.txt` after copying the manifest from the full workspace bundle. The manifest enumerates the completed KF21 workspace, not only patch files.
4. Run `python scripts/kf21_source_guard.py` and the KF20/KF19/KF18 predecessor guards.
5. Run `bash scripts/kf21_qualification.sh` in an environment with the locked Rust toolchain. Set `KF21_RUN_DB_TESTS=1` only when dedicated disposable PostgreSQL/MySQL databases and all migration/platform/verifier credentials are configured.

The patch contains only new and modified files; it does not delete baseline paths. Do not apply it to a workspace other than the KF20 baseline without first reconciling differences.

## Rollback

Stop KF21 broker instances before rolling back the code. Preserve KF21 provenance columns and data when possible: older KF20 code can ignore nullable additive columns. Do not run the KF21 down migration against a database containing provenance records unless those records have been exported under an approved retention procedure. If rollback requires removing the schema, first preserve immutable audit evidence and obtain an operator-approved change record.
