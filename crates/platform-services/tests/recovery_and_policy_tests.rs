use kernel::digest::ContentDigest;
use kernel::identity::{EnvironmentId, OrganizationId, PrincipalId, TenantId};
use platform_services::compliance::{
    EnterprisePolicy, ExceptionRegistry, PolicyEngine, PolicyError, PolicyException, PolicyRule,
    PolicySeverity,
};
use platform_services::recovery::{
    BackupComponent, BackupComponentType, BackupManifest, BackupManifestId, BackupPolicy,
    BackupScope, DrillComponentData, PointInTimeRecoveryDrill, RecoveryError, RecoveryPlanner,
    RestorePhase,
};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tokio::sync::RwLock;

#[test]
fn test_backup_manifest_integrity_and_checksum_verification() {
    let org_id = OrganizationId::new();
    let env_id = EnvironmentId::new();
    let now = SystemTime::now();

    let db_bytes = b"PostgreSQL dump: CREATE TABLE enterprise_records (...);";
    let meta_bytes = b"Configuration JSON: {\"version\": \"10.0.0\"}";

    let db_checksum = ContentDigest::of_bytes(db_bytes).to_hex();
    let meta_checksum = ContentDigest::of_bytes(meta_bytes).to_hex();

    let components = vec![
        BackupComponent {
            component_type: BackupComponentType::Database,
            size_bytes: db_bytes.len() as u64,
            checksum_sha256: db_checksum.clone(),
            path_or_uri: "s3://backups/db.dump".to_string(),
        },
        BackupComponent {
            component_type: BackupComponentType::Metadata,
            size_bytes: meta_bytes.len() as u64,
            checksum_sha256: meta_checksum.clone(),
            path_or_uri: "s3://backups/meta.json".to_string(),
        },
    ];

    let manifest = BackupManifest::new(
        BackupManifestId::new_v7(),
        BackupScope::Organization {
            organization_id: org_id,
            environment_id: env_id,
        },
        BackupPolicy::default(),
        now,
        components,
        60,
    );

    // 1. Valid manifest integrity
    assert!(manifest.verify_manifest_integrity().is_ok());

    // 2. Valid component checksums
    assert!(manifest
        .verify_component_checksum(&BackupComponentType::Database, db_bytes)
        .is_ok());
    assert!(manifest
        .verify_component_checksum(&BackupComponentType::Metadata, meta_bytes)
        .is_ok());

    // 3. Tampered component data detected
    let tampered_db = b"Tampered malicious bytes";
    let err = manifest
        .verify_component_checksum(&BackupComponentType::Database, tampered_db)
        .unwrap_err();
    assert!(matches!(
        err,
        RecoveryError::ComponentChecksumMismatch { .. }
    ));

    // 4. Tampered manifest digest detected
    let mut tampered_manifest = manifest.clone();
    tampered_manifest.manifest_digest_sha256 = "0123456789abcdef".to_string();
    let err = tampered_manifest.verify_manifest_integrity().unwrap_err();
    assert!(matches!(err, RecoveryError::ManifestDigestMismatch { .. }));
}

#[test]
fn test_organization_and_tenant_restore_boundaries() {
    let org_id = OrganizationId::new();
    let env_id = EnvironmentId::new();
    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();
    let now = SystemTime::now();

    // Tenant A scoped manifest
    let manifest_tenant_a = BackupManifest::new(
        BackupManifestId::new_v7(),
        BackupScope::Tenant {
            organization_id: org_id,
            environment_id: env_id,
            tenant_id: tenant_a,
        },
        BackupPolicy::default(),
        now,
        vec![BackupComponent {
            component_type: BackupComponentType::TenantPartition { tenant_id: tenant_a },
            size_bytes: 1024,
            checksum_sha256: ContentDigest::of_bytes(b"tenant_a_data").to_hex(),
            path_or_uri: "s3://backups/tenant_a.bin".to_string(),
        }],
        15,
    );

    // 1. Attempting organization restore from tenant manifest fails fail-closed
    let org_restore_err = RecoveryPlanner::plan_organization_restore(
        &manifest_tenant_a,
        org_id,
        env_id,
        None,
        now,
    )
    .unwrap_err();
    assert!(matches!(
        org_restore_err,
        RecoveryError::IncompatibleRestoreScope { .. }
    ));

    // 2. Attempting to restore Tenant B using Tenant A manifest fails
    let tenant_restore_err =
        RecoveryPlanner::plan_tenant_restore(&manifest_tenant_a, tenant_b, None, now).unwrap_err();
    assert!(matches!(
        tenant_restore_err,
        RecoveryError::TenantBoundaryViolation { .. }
    ));

    // 3. Valid Tenant A restore succeeds
    let plan =
        RecoveryPlanner::plan_tenant_restore(&manifest_tenant_a, tenant_a, None, now).unwrap();
    assert_eq!(plan.manifest_id, manifest_tenant_a.manifest_id);
    assert_eq!(plan.current_phase, RestorePhase::Preflight);
}

#[test]
fn test_point_in_time_recovery_drill_execution() {
    let org_id = OrganizationId::new();
    let env_id = EnvironmentId::new();
    let tenant_id = TenantId::new();
    let other_tenant = TenantId::new();
    let now = SystemTime::now();

    let raw_data = b"Tenant 100% verified partition data";
    let data_checksum = ContentDigest::of_bytes(raw_data).to_hex();

    let manifest = BackupManifest::new(
        BackupManifestId::new_v7(),
        BackupScope::Tenant {
            organization_id: org_id,
            environment_id: env_id,
            tenant_id,
        },
        BackupPolicy {
            rpo_target_seconds: 60,
            rto_target_seconds: 1800,
            retention_days: 14,
            geo_replicated: true,
            target_regions: Vec::new(),
        },
        now,
        vec![BackupComponent {
            component_type: BackupComponentType::TenantPartition { tenant_id },
            size_bytes: raw_data.len() as u64,
            checksum_sha256: data_checksum,
            path_or_uri: "s3://backups/tenant.bin".to_string(),
        }],
        30,
    );

    // 1. Execute valid drill
    let plan = RecoveryPlanner::plan_tenant_restore(&manifest, tenant_id, None, now).unwrap();
    let drill_data = vec![DrillComponentData {
        component_type: BackupComponentType::TenantPartition { tenant_id },
        data: raw_data.to_vec(),
        touched_tenant: Some(tenant_id),
    }];

    let result = PointInTimeRecoveryDrill::execute_drill(plan, &manifest, &drill_data).unwrap();
    assert!(result.rto_achieved);
    assert_eq!(result.phases_completed.len(), 7);
    assert_eq!(result.restored_bytes, raw_data.len() as u64);

    // 2. Cross-tenant contamination detection: data touches other_tenant!
    let plan_contaminated =
        RecoveryPlanner::plan_tenant_restore(&manifest, tenant_id, None, now).unwrap();
    let contaminated_data = vec![DrillComponentData {
        component_type: BackupComponentType::TenantPartition { tenant_id },
        data: raw_data.to_vec(),
        touched_tenant: Some(other_tenant),
    }];

    let err = PointInTimeRecoveryDrill::execute_drill(
        plan_contaminated,
        &manifest,
        &contaminated_data,
    )
    .unwrap_err();
    assert!(matches!(
        err,
        RecoveryError::CrossTenantContamination { .. }
    ));
}

#[tokio::test]
async fn test_policy_engine_evaluation_and_compliance() {
    let org_id = OrganizationId::new();
    let now = SystemTime::now();

    let policy = EnterprisePolicy::new(
        "POL-SEC-01".to_string(),
        1,
        "Enterprise Core Security Policy".to_string(),
        vec![
            PolicyRule {
                rule_id: "RULE-ENC-001".to_string(),
                name: "EncryptionAtRestRequired".to_string(),
                description: "All customer storage must be AES-256 or ChaCha20 encrypted at rest"
                    .to_string(),
                severity: PolicySeverity::Critical,
            },
            PolicyRule {
                rule_id: "RULE-TLS-002".to_string(),
                name: "MutualTlsMandatory".to_string(),
                description: "All inter-service traffic must use TLS 1.3 mTLS".to_string(),
                severity: PolicySeverity::High,
            },
        ],
    );

    let registry = Arc::new(RwLock::new(ExceptionRegistry::new()));
    let engine = PolicyEngine::new(policy, registry);

    // 1. Compliant resource (no violations detected)
    let res = engine
        .evaluate(&org_id, None, "db-cluster-prod", Vec::new(), now)
        .await
        .unwrap();
    assert!(res.is_compliant);
    assert!(res.violations.is_empty());

    // 2. Non-compliant resource (violation detected)
    let detected = vec![(
        "RULE-ENC-001".to_string(),
        "Volume /dev/sdb is unencrypted".to_string(),
    )];
    let res = engine
        .evaluate(&org_id, None, "db-cluster-unencrypted", detected, now)
        .await
        .unwrap();
    assert!(!res.is_compliant);
    assert_eq!(res.violations.len(), 1);
    assert_eq!(res.violations[0].severity, PolicySeverity::Critical);
}

#[tokio::test]
async fn test_policy_exception_registry_governance_and_expiry() {
    let org_id = OrganizationId::new();
    let owner_id = PrincipalId::new();
    let approver_id = PrincipalId::new();
    let now = SystemTime::now();

    let policy = EnterprisePolicy::new(
        "POL-SEC-01".to_string(),
        1,
        "Enterprise Core Security Policy".to_string(),
        vec![PolicyRule {
            rule_id: "RULE-ENC-001".to_string(),
            name: "EncryptionAtRestRequired".to_string(),
            description: "Encrypted at rest".to_string(),
            severity: PolicySeverity::Critical,
        }],
    );

    let registry = Arc::new(RwLock::new(ExceptionRegistry::new()));

    // 1. Prohibit self-approval
    let self_approved_ex = PolicyException {
        exception_id: "EX-001".to_string(),
        policy_id: "POL-SEC-01".to_string(),
        rule_id: "RULE-ENC-001".to_string(),
        organization_id: org_id,
        tenant_id: None,
        owner_id,
        approved_by: owner_id, // Self approval!
        justification: "Temporary migration".to_string(),
        granted_at: now,
        expires_at: now + Duration::from_secs(3600),
    };

    let err = registry
        .write()
        .await
        .register_exception(self_approved_ex)
        .unwrap_err();
    assert!(matches!(err, PolicyError::SelfApprovalDenied { .. }));

    // 2. Prohibit empty justification
    let empty_just_ex = PolicyException {
        exception_id: "EX-002".to_string(),
        policy_id: "POL-SEC-01".to_string(),
        rule_id: "RULE-ENC-001".to_string(),
        organization_id: org_id,
        tenant_id: None,
        owner_id,
        approved_by: approver_id,
        justification: "   ".to_string(),
        granted_at: now,
        expires_at: now + Duration::from_secs(3600),
    };
    let err = registry
        .write()
        .await
        .register_exception(empty_just_ex)
        .unwrap_err();
    assert!(matches!(err, PolicyError::EmptyJustification));

    // 3. Register valid exception and verify exemption
    let valid_ex = PolicyException {
        exception_id: "EX-VALID-001".to_string(),
        policy_id: "POL-SEC-01".to_string(),
        rule_id: "RULE-ENC-001".to_string(),
        organization_id: org_id,
        tenant_id: None,
        owner_id,
        approved_by: approver_id,
        justification: "Legacy data store undergoing migration to AES-GCM".to_string(),
        granted_at: now,
        expires_at: now + Duration::from_secs(3600),
    };
    registry
        .write()
        .await
        .register_exception(valid_ex)
        .unwrap();

    let engine = PolicyEngine::new(policy, registry.clone());
    let detected = vec![(
        "RULE-ENC-001".to_string(),
        "Volume is currently unencrypted".to_string(),
    )];

    let res = engine
        .evaluate(&org_id, None, "legacy-volume", detected.clone(), now)
        .await
        .unwrap();
    assert!(res.is_compliant);
    assert_eq!(res.exemptions_applied, vec!["EX-VALID-001".to_string()]);

    // 4. Time travel past expiration: exception expires, evaluation fails closed
    let future_time = now + Duration::from_secs(7200);
    let res_future = engine
        .evaluate(&org_id, None, "legacy-volume", detected, future_time)
        .await
        .unwrap();
    assert!(!res_future.is_compliant);
    assert_eq!(res_future.violations.len(), 1);
    assert!(res_future.violations[0].message.contains("Expired exception"));
}
