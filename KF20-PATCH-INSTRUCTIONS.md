# KF20 Incremental Patch Instructions

Baseline: `KELSON_KF19_FLEET_MEMBERSHIP_AND_LEGACY_RETIREMENT.zip`.

This patch is an overlay for the exact KF19 workspace. Extract it into the directory containing `kelson_nrb_next/`, preserving the folder paths. It contains all KF20-added and modified files; no baseline files are deleted. Back up the baseline before applying.

After extraction, `KF20-SHA256-MANIFEST.txt` lists the SHA-256 of every file in the resulting workspace except the manifest itself. Verify with the SHA-256 utility of your platform.

The patch does not make production deployment decisions. Review the KF20 implementation report and complete all external qualification gates before enabling serving-host trust enforcement.
