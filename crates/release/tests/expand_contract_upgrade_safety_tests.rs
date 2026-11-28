//! Verification tests for Expand/Contract Upgrade Safety & Zero-Downtime Schema Evolution (Phase 7 - P7.5).
//!
//! Enforces:
//! - REL-001: Additive-only Expand migrations preserve backward compatibility for active generations.
//! - REL-002: Destructive column/field drops during Expand phase are strictly rejected.
//! - REL-003: Contract migrations are refused if an active or retiring generation still references the field.
//! - REL-004: Safe zero-downtime rollback from candidate version N+1 to current version N.

use release::compatibility::{
    CompatibilityMode, SchemaCompatibilityChecker, SchemaDefinition, SchemaEvolutionError,
};

#[test]
fn test_p75_additive_expand_phase_succeeds_and_preserves_backward_compat() {
    let schema_v1 = SchemaDefinition {
        name: "orders".to_string(),
        version: 1,
        fields: vec![
            "id".to_string(),
            "tenant_id".to_string(),
            "total_cents".to_string(),
        ],
    };

    // Expand phase: Additive nullable/defaulted columns 'currency' and 'discount_cents'
    let schema_v2_expand = SchemaDefinition {
        name: "orders".to_string(),
        version: 2,
        fields: vec![
            "id".to_string(),
            "tenant_id".to_string(),
            "total_cents".to_string(),
            "currency".to_string(),
            "discount_cents".to_string(),
        ],
    };

    // 1. Validate expand phase passes
    let res = SchemaCompatibilityChecker::validate_expand_phase(&schema_v1, &schema_v2_expand);
    assert!(
        res.is_ok(),
        "Additive expand migration must pass validation"
    );

    // 2. Validate backward compatibility mode
    assert!(
        SchemaCompatibilityChecker::check(
            &schema_v1,
            &schema_v2_expand,
            CompatibilityMode::Backward
        ),
        "Version 2 expanded schema must be backward compatible with Version 1 clients"
    );
}

#[test]
fn test_p75_destructive_field_drop_during_expand_phase_rejected() {
    let schema_v1 = SchemaDefinition {
        name: "orders".to_string(),
        version: 1,
        fields: vec![
            "id".to_string(),
            "tenant_id".to_string(),
            "total_cents".to_string(),
            "legacy_status".to_string(),
        ],
    };

    // Faulty expand phase: attempts to drop 'legacy_status' prematurely
    let schema_v2_bad_expand = SchemaDefinition {
        name: "orders".to_string(),
        version: 2,
        fields: vec![
            "id".to_string(),
            "tenant_id".to_string(),
            "total_cents".to_string(),
            "new_status".to_string(),
        ],
    };

    let err = SchemaCompatibilityChecker::validate_expand_phase(&schema_v1, &schema_v2_bad_expand)
        .expect_err("Premature field drop in Expand phase must be rejected");

    assert_eq!(
        err,
        SchemaEvolutionError::DestructiveFieldRemoval {
            field: "legacy_status".to_string(),
        }
    );
}

#[test]
fn test_p75_contract_phase_blocked_while_active_generation_depends_on_field() {
    let schema_v2_contract = SchemaDefinition {
        name: "orders".to_string(),
        version: 3,
        fields: vec![
            "id".to_string(),
            "tenant_id".to_string(),
            "total_cents".to_string(),
            "new_status".to_string(),
        ],
    };

    // Active generation 101 still executing in-flight requests that read 'legacy_status'
    let active_generations = vec![
        (
            "gen-101".to_string(),
            vec!["id".to_string(), "legacy_status".to_string()],
        ),
        (
            "gen-102".to_string(),
            vec!["id".to_string(), "new_status".to_string()],
        ),
    ];

    let err = SchemaCompatibilityChecker::validate_contract_phase(
        &schema_v2_contract,
        &active_generations,
    )
    .expect_err("Contract phase must be refused while Generation 101 still requires legacy_status");

    match err {
        SchemaEvolutionError::ActiveGenerationDependency {
            generation_id,
            field,
        } => {
            assert_eq!(generation_id, "gen-101");
            assert_eq!(field, "legacy_status");
        }
        other => panic!("Expected ActiveGenerationDependency, got {other:?}"),
    }
}

#[test]
fn test_p75_contract_phase_succeeds_once_all_active_generations_drain() {
    let schema_v3_contract = SchemaDefinition {
        name: "orders".to_string(),
        version: 3,
        fields: vec![
            "id".to_string(),
            "tenant_id".to_string(),
            "total_cents".to_string(),
            "new_status".to_string(),
        ],
    };

    // Generation 101 has retired; all active generations now only depend on new fields
    let active_generations = vec![
        (
            "gen-102".to_string(),
            vec!["id".to_string(), "new_status".to_string()],
        ),
        (
            "gen-103".to_string(),
            vec![
                "id".to_string(),
                "total_cents".to_string(),
                "new_status".to_string(),
            ],
        ),
    ];

    let res = SchemaCompatibilityChecker::validate_contract_phase(
        &schema_v3_contract,
        &active_generations,
    );
    assert!(
        res.is_ok(),
        "Contract phase must succeed once legacy generations are retired"
    );
}

#[test]
fn test_p75_safe_rollback_guarantee() {
    let schema_v1 = SchemaDefinition {
        name: "customers".to_string(),
        version: 1,
        fields: vec!["id".to_string(), "name".to_string()],
    };

    let schema_v2_expand = SchemaDefinition {
        name: "customers".to_string(),
        version: 2,
        fields: vec![
            "id".to_string(),
            "name".to_string(),
            "email_verified".to_string(),
        ],
    };

    // In a canary deployment rollback, version 1 binary runs against schema_v2_expand.
    // Backward compatibility ensures that all version 1 fields are present and accessible.
    assert!(
        SchemaCompatibilityChecker::check(
            &schema_v1,
            &schema_v2_expand,
            CompatibilityMode::Backward
        ),
        "Rollback to Version 1 is guaranteed safe under expand schema"
    );
}
