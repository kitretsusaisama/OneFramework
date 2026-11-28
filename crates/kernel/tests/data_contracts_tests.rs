//! Tests for KELSON Enterprise Data Contracts and Schema Primitives (P17.1).

use kernel::data::{
    DataClassification, DataContract, DataContractId, DataContractSla, DataError, DataField,
    DataFieldType, DataSchemaDefinition, DataSchemaVersion, DatasetId,
};

#[test]
fn test_dataset_id_validation() {
    let valid = DatasetId::new("enterprise.finance.gl_entries");
    assert!(valid.is_ok());
    assert_eq!(valid.unwrap().as_str(), "enterprise.finance.gl_entries");

    let empty = DatasetId::new("   ");
    assert!(empty.is_err());
}

#[test]
fn test_schema_definition_and_classification() {
    let fields = vec![
        DataField::new("id", DataFieldType::Int64, false)
            .with_classification(DataClassification::Internal),
        DataField::new("account_name", DataFieldType::String, false)
            .with_classification(DataClassification::Confidential),
        DataField::new("ssn_hash", DataFieldType::String, true)
            .with_classification(DataClassification::Restricted),
    ];

    let version = DataSchemaVersion::new(1, 0, 0);
    let schema = DataSchemaDefinition::new("accounts_schema", version, fields)
        .with_primary_key(vec!["id".to_string()]);

    assert_eq!(schema.version.to_string(), "v1.0.0");
    assert_eq!(
        schema.highest_classification(),
        DataClassification::Restricted
    );
    assert_eq!(schema.field("account_name").unwrap().nullable, false);
}

#[test]
fn test_schema_version_compatibility() {
    let v1_0 = DataSchemaVersion::new(1, 0, 0);
    let v1_1 = DataSchemaVersion::new(1, 1, 0);
    let v2_0 = DataSchemaVersion::new(2, 0, 0);

    assert!(v1_1.is_backward_compatible_with(&v1_0));
    assert!(!v1_0.is_backward_compatible_with(&v1_1));
    assert!(!v2_0.is_backward_compatible_with(&v1_0));
}

#[test]
fn test_data_contract_composition_and_error() {
    let contract_id = DataContractId::new("contract.finance.gl").unwrap();
    let dataset_id = DatasetId::new("finance.gl").unwrap();
    let schema = DataSchemaDefinition::new(
        "gl_schema",
        DataSchemaVersion::new(1, 0, 0),
        vec![DataField::new("amount", DataFieldType::Float64, false)],
    );

    let contract = DataContract::new(contract_id, dataset_id, schema, "finance-data-team")
        .with_sla(DataContractSla {
            freshness_seconds: 1800,
            target_p95_latency_ms: 250,
            availability_target_percent: 99.95,
        });

    assert_eq!(contract.owner_team, "finance-data-team");
    assert_eq!(contract.sla.freshness_seconds, 1800);

    let err = DataError::ContractViolation("Missing required SLA compliance".to_string());
    assert!(err.to_string().contains("Contract violation"));
}
