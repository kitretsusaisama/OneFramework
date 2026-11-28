//! Tests for Enterprise Data Governance, Lineage Tracking & Deletion (P13.1, P13-DATA-001 to P13-DATA-005).

use kernel::data::{DataAccessRequest, DataClassification, DataResource};
use kernel::identity::{PrincipalId, TenantId};
use platform_services::compliance::{
    DataDeletionStatus, DataGovernanceEngine, DataGovernanceError, DataRetentionPolicy,
};

#[test]
fn test_data_access_tenant_isolation_and_classification_ceiling() {
    let engine = DataGovernanceEngine::new();
    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();
    let principal = PrincipalId::new();

    let confidential_doc = DataResource::new(
        "docs/strategy-2027",
        tenant_a,
        DataClassification::Confidential,
    );

    // 1. Success: same tenant, caller cleared up to Confidential
    let req_ok = DataAccessRequest {
        principal_id: principal,
        tenant_id: tenant_a,
        resource_id: "docs/strategy-2027".to_string(),
        requested_classification: DataClassification::Confidential,
        operation: "READ".to_string(),
        caller_region: None,
    };
    let decision_ok =
        engine.evaluate_access(&req_ok, &confidential_doc, DataClassification::Confidential);
    assert!(
        decision_ok.allowed,
        "Access should be allowed for authorized tenant"
    );

    // 2. Cross-tenant denial: tenant_b attempts to access tenant_a resource
    let req_cross = DataAccessRequest {
        principal_id: principal,
        tenant_id: tenant_b,
        resource_id: "docs/strategy-2027".to_string(),
        requested_classification: DataClassification::Confidential,
        operation: "READ".to_string(),
        caller_region: None,
    };
    let decision_cross = engine.evaluate_access(
        &req_cross,
        &confidential_doc,
        DataClassification::Confidential,
    );
    assert!(
        !decision_cross.allowed,
        "Cross-tenant access must be denied fail-closed"
    );
    assert!(decision_cross.reason.contains("Tenant boundary violation"));

    // 3. Classification ceiling denial: caller only cleared for Internal
    let decision_ceiling =
        engine.evaluate_access(&req_ok, &confidential_doc, DataClassification::Internal);
    assert!(
        !decision_ceiling.allowed,
        "Classification exceeding clearance must be denied"
    );
    assert!(decision_ceiling
        .reason
        .contains("Classification ceiling violation"));
}

#[test]
fn test_data_access_residency_enforcement() {
    let engine = DataGovernanceEngine::new();
    let tenant = TenantId::new();
    let principal = PrincipalId::new();

    let pinned_resource =
        DataResource::new("db/eu-customers", tenant, DataClassification::Restricted)
            .with_residency("eu-west-1");

    // Access from same region succeeds
    let req_eu = DataAccessRequest {
        principal_id: principal,
        tenant_id: tenant,
        resource_id: "db/eu-customers".to_string(),
        requested_classification: DataClassification::Restricted,
        operation: "QUERY".to_string(),
        caller_region: Some("eu-west-1".to_string()),
    };
    assert!(
        engine
            .evaluate_access(&req_eu, &pinned_resource, DataClassification::Restricted)
            .allowed
    );

    // Access from foreign region is blocked fail-closed
    let req_us = DataAccessRequest {
        principal_id: principal,
        tenant_id: tenant,
        resource_id: "db/eu-customers".to_string(),
        requested_classification: DataClassification::Restricted,
        operation: "QUERY".to_string(),
        caller_region: Some("us-east-1".to_string()),
    };
    let dec = engine.evaluate_access(&req_us, &pinned_resource, DataClassification::Restricted);
    assert!(!dec.allowed);
    assert!(dec.reason.contains("Residency violation"));
}

#[tokio::test]
async fn test_cryptographic_lineage_hash_chaining() {
    let engine = DataGovernanceEngine::new();
    let tenant = TenantId::new();

    // 1. Append step 1
    let r1 = engine
        .record_lineage(
            tenant,
            "raw_events/clickstream.csv",
            "staging/cleaned_events.parquet",
            "xform-sanitize-v1",
            DataClassification::Internal,
            "2026-11-18T10:00:00Z",
        )
        .await
        .expect("Lineage 1 recorded");

    assert_eq!(r1.sequence, 1);
    assert_eq!(
        r1.prev_lineage_hash,
        "0000000000000000000000000000000000000000000000000000000000000000"
    );

    // 2. Append step 2
    let r2 = engine
        .record_lineage(
            tenant,
            "staging/cleaned_events.parquet",
            "analytics/daily_aggregates.parquet",
            "xform-rollup-v2",
            DataClassification::Internal,
            "2026-11-18T10:05:00Z",
        )
        .await
        .expect("Lineage 2 recorded");

    assert_eq!(r2.sequence, 2);
    assert_eq!(r2.prev_lineage_hash, r1.lineage_hash);

    // 3. Verify integrity
    assert!(engine.verify_lineage_integrity(tenant).await.unwrap());
}

#[tokio::test]
async fn test_legal_hold_and_verifiable_deletion_lifecycle() {
    let engine = DataGovernanceEngine::new();
    let tenant = TenantId::new();

    // 1. Set retention policy with active legal hold
    engine
        .set_retention_policy(DataRetentionPolicy {
            policy_id: "litigation-hold-case-8821".to_string(),
            tenant_id: tenant,
            retention_days: 2555,
            legal_hold: true,
        })
        .await;

    // 2. Attempt deletion while under legal hold: must be BLOCKED fail-closed
    let err = engine
        .request_deletion(
            "del-001",
            tenant,
            "records/claim-9912",
            "2026-11-18T11:00:00Z",
        )
        .await
        .unwrap_err();

    assert!(
        matches!(err, DataGovernanceError::LegalHoldActive(res) if res == "records/claim-9912")
    );

    // 3. Lift legal hold
    engine
        .set_retention_policy(DataRetentionPolicy {
            policy_id: "litigation-hold-case-8821".to_string(),
            tenant_id: tenant,
            retention_days: 2555,
            legal_hold: false,
        })
        .await;

    // 4. Request deletion successfully
    let req = engine
        .request_deletion(
            "del-001",
            tenant,
            "records/claim-9912",
            "2026-11-18T11:01:00Z",
        )
        .await
        .expect("Deletion authorized");

    assert_eq!(req.status, DataDeletionStatus::Authorized);

    // 5. Complete and verify deletion
    let verified = engine
        .verify_deletion_completion("del-001", "2026-11-18T11:05:00Z")
        .await
        .expect("Deletion verified");

    assert_eq!(verified.status, DataDeletionStatus::VerifiedDeleted);
    assert_eq!(
        verified.completed_at_utc.as_deref(),
        Some("2026-11-18T11:05:00Z")
    );
}
