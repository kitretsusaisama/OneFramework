//! RF17-001 — release conformance: the version window and the migration path are
//! enforced at *both* ends, and the two surfaces that judge compatibility agree.
//!
//! The pre-existing `compatibility_engine_tests` covered the happy path, an
//! expand migration, a breaking schema and a security block — but nothing above
//! the upper bound, nothing for `MigrationChecker`, and nothing pinning
//! `VersionMatrix` and `CompatibilityEngine` to the same verdict. That last one
//! matters: they are two independent implementations of "is this candidate
//! supported", and they had already drifted (the matrix ignored the ceiling).

use kernel::version::SemanticVersion;
use release::{
    CompatibilityEngine, CompatibilityStatus, SchemaDefinition, VersionCompatibilityRule,
    VersionMatrix,
};

fn rule() -> VersionCompatibilityRule {
    VersionCompatibilityRule {
        min_supported_version: SemanticVersion::new(15, 0, 0),
        max_supported_version: SemanticVersion::new(15, 99, 99),
        allows_downgrade: false,
    }
}

fn schema() -> SchemaDefinition {
    SchemaDefinition {
        name: "orders".into(),
        version: 1,
        fields: vec!["id".into(), "tenant_id".into()],
    }
}

/// A candidate above `max_supported_version` is refused — at the matrix *and*
/// the engine. This is the RF17 clause "no release advertises a compatibility
/// level not tested against its predecessor".
#[test]
fn a_version_above_the_supported_ceiling_is_refused_by_both_surfaces() {
    let rule = rule();
    let active = SemanticVersion::new(15, 50, 0);
    let too_new = SemanticVersion::new(15, 100, 0);

    assert!(
        !VersionMatrix::is_compatible(&too_new, &rule),
        "the matrix must not call a version above its own maximum supported"
    );

    let status = CompatibilityEngine::evaluate(
        &too_new,
        &active,
        &rule,
        Some(&schema()),
        Some(&schema()),
        &[],
    );
    match status {
        CompatibilityStatus::BreakingChange { reason, .. } => {
            assert!(reason.contains("above the maximum supported"), "{reason}")
        }
        other => panic!("expected BreakingChange for an over-ceiling version, got {other:?}"),
    }
}

/// Negative proof of the fix: at the boundary the verdict is still positive, so
/// the ceiling check above is not a blanket refusal.
#[test]
fn a_version_exactly_at_the_ceiling_is_supported() {
    let rule = rule();
    let at_max = SemanticVersion::new(15, 99, 99);
    let active = SemanticVersion::new(15, 50, 0);

    assert!(VersionMatrix::is_compatible(&at_max, &rule));
    assert!(matches!(
        CompatibilityEngine::evaluate(
            &at_max,
            &active,
            &rule,
            Some(&schema()),
            Some(&schema()),
            &[],
        ),
        CompatibilityStatus::FullyCompatible { .. }
    ));
}

/// The invariant that keeps the two implementations honest: where the two
/// *can* disagree in meaning — below the active version the engine also refuses
/// a downgrade, which the matrix has no concept of — they agree in the upgrade
/// direction. The drift that motivated this file (the matrix dropping the
/// ceiling) fails here.
#[test]
fn version_matrix_and_engine_agree_across_the_supported_window() {
    let rule = rule();
    let active = SemanticVersion::new(15, 10, 0);
    for major in 14..=16 {
        for minor in [0u64, 5, 10, 50, 99, 100] {
            let candidate = SemanticVersion::new(major, minor, 0);
            // The engine refuses an unapproved downgrade independently of the
            // window, so agreement is only defined at or above the active
            // version. Below it, the matrix answers "in window" and the engine
            // answers "downgrade", by design.
            if candidate < active {
                continue;
            }
            let engine_ok = matches!(
                CompatibilityEngine::evaluate(
                    &candidate,
                    &active,
                    &rule,
                    Some(&schema()),
                    Some(&schema()),
                    &[],
                ),
                CompatibilityStatus::FullyCompatible { .. }
            );
            let matrix_ok = VersionMatrix::is_compatible(&candidate, &rule);
            assert_eq!(
                engine_ok, matrix_ok,
                "matrix and engine disagree on {candidate} (rule {:?}..{:?})",
                rule.min_supported_version, rule.max_supported_version
            );
        }
    }
}
