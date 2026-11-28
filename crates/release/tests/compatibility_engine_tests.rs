use kernel::version::SemanticVersion;
use release::{
    CompatibilityEngine, CompatibilityStatus, SchemaDefinition, SecurityAdvisoryBlock,
    VersionCompatibilityRule,
};

#[test]
fn test_compatibility_engine_evaluations() {
    let active_ver = SemanticVersion::new(15, 1, 0);
    let rule = VersionCompatibilityRule {
        min_supported_version: SemanticVersion::new(15, 0, 0),
        max_supported_version: SemanticVersion::new(15, 99, 99),
        allows_downgrade: false,
    };

    let active_schema = SchemaDefinition {
        name: "orders".to_string(),
        version: 1,
        fields: vec![
            "id".to_string(),
            "tenant_id".to_string(),
            "amount".to_string(),
        ],
    };

    // 1. Fully compatible candidate
    let cand_ver_compat = SemanticVersion::new(15, 2, 0);
    let res = CompatibilityEngine::evaluate(
        &cand_ver_compat,
        &active_ver,
        &rule,
        Some(&active_schema),
        Some(&active_schema),
        &[],
    );
    assert!(matches!(res, CompatibilityStatus::FullyCompatible { .. }));

    // 2. Compatible with Expand migration (added field "currency", version 2)
    let expanded_schema = SchemaDefinition {
        name: "orders".to_string(),
        version: 2,
        fields: vec![
            "id".to_string(),
            "tenant_id".to_string(),
            "amount".to_string(),
            "currency".to_string(),
        ],
    };
    let res_migration = CompatibilityEngine::evaluate(
        &cand_ver_compat,
        &active_ver,
        &rule,
        Some(&expanded_schema),
        Some(&active_schema),
        &[],
    );
    match res_migration {
        CompatibilityStatus::CompatibleWithMigration {
            migration_version,
            evidence,
        } => {
            assert_eq!(migration_version, "v2");
            assert!(evidence.contains("1 new fields"));
        }
        other => panic!("Expected CompatibleWithMigration, got {:?}", other),
    }

    // 3. Breaking schema change: drops "tenant_id" field
    let broken_schema = SchemaDefinition {
        name: "orders".to_string(),
        version: 3,
        fields: vec!["id".to_string(), "amount".to_string()],
    };
    let res_broken = CompatibilityEngine::evaluate(
        &cand_ver_compat,
        &active_ver,
        &rule,
        Some(&broken_schema),
        Some(&active_schema),
        &[],
    );
    match res_broken {
        CompatibilityStatus::BreakingChange { reason, .. } => {
            assert!(reason.contains("removes active fields"));
        }
        other => panic!("Expected BreakingChange, got {:?}", other),
    }

    // 4. Downgrade rejected when rule.allows_downgrade = false
    let older_ver = SemanticVersion::new(15, 0, 5);
    let res_downgrade = CompatibilityEngine::evaluate(
        &older_ver,
        &active_ver,
        &rule,
        Some(&active_schema),
        Some(&active_schema),
        &[],
    );
    assert!(matches!(
        res_downgrade,
        CompatibilityStatus::BreakingChange { .. }
    ));

    // 5. Security blocked fail-closed by advisory
    let advisories = vec![SecurityAdvisoryBlock {
        advisory_id: "KSN-ADV-2027-009".to_string(),
        affected_version: SemanticVersion::new(15, 2, 0),
        reason: "Remote capability leak in unauthenticated headers".to_string(),
    }];
    let res_blocked = CompatibilityEngine::evaluate(
        &cand_ver_compat,
        &active_ver,
        &rule,
        Some(&active_schema),
        Some(&active_schema),
        &advisories,
    );
    match res_blocked {
        CompatibilityStatus::SecurityBlocked {
            reason,
            advisory_id,
        } => {
            assert_eq!(advisory_id, Some("KSN-ADV-2027-009".to_string()));
            assert!(reason.contains("Remote capability leak"));
        }
        other => panic!("Expected SecurityBlocked, got {:?}", other),
    }
}
