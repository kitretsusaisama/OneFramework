//! Tests for Enterprise Data Classification (P13.1, P13-DATA-001).

use kernel::data::{DataAccessDecision, DataClassification, DataResource};
use kernel::identity::TenantId;

#[test]
fn test_data_classification_hierarchy_invariants() {
    // 1. Strict mathematical hierarchy
    assert!(DataClassification::Public < DataClassification::Internal);
    assert!(DataClassification::Internal < DataClassification::Confidential);
    assert!(DataClassification::Confidential < DataClassification::Restricted);
    assert!(DataClassification::Restricted < DataClassification::Regulated);

    // 2. Transitive ordering
    assert!(DataClassification::Public < DataClassification::Regulated);
    assert!(DataClassification::Internal < DataClassification::Restricted);

    // 3. String representation
    assert_eq!(DataClassification::Public.to_string(), "PUBLIC");
    assert_eq!(DataClassification::Regulated.to_string(), "REGULATED");
}

#[test]
fn test_data_resource_construction_and_metadata() {
    let tenant_id = TenantId::new();
    let resource = DataResource::new(
        "patients/record-9981",
        tenant_id,
        DataClassification::Regulated,
    )
    .with_labels(vec!["phi".to_string(), "hipaa".to_string()])
    .with_residency("us-east-1");

    assert_eq!(resource.resource_id, "patients/record-9981");
    assert_eq!(resource.tenant_id, tenant_id);
    assert_eq!(resource.classification, DataClassification::Regulated);
    assert_eq!(resource.labels.len(), 2);
    assert_eq!(resource.residency_region.as_deref(), Some("us-east-1"));
}

#[test]
fn test_data_access_decision_types() {
    let allow = DataAccessDecision::allow(DataClassification::Confidential);
    assert!(allow.allowed);
    assert_eq!(
        allow.max_classification_permitted,
        DataClassification::Confidential
    );

    let deny = DataAccessDecision::deny(
        "Resource is RESTRICTED but principal only cleared for INTERNAL",
        DataClassification::Internal,
    );
    assert!(!deny.allowed);
    assert!(deny.reason.contains("RESTRICTED"));
    assert_eq!(
        deny.max_classification_permitted,
        DataClassification::Internal
    );
}
