//! Integration tests for EventContractRegistry and Schema Evolution (Gate P14-EVENT).

use kernel::identity::TenantId;
use platform_services::events::{
    ContractRegistryError, EventCompatibilityPolicy, EventContractRegistry, EventEnvelope,
    EventSchema, EventSchemaVersion, FieldDefinition,
};
use serde_json::json;

#[test]
fn test_schema_registration_and_content_digest() {
    let registry = EventContractRegistry::new();
    let schema_v1 = EventSchema::new(
        "order.created",
        EventSchemaVersion::new(1, 0, 0),
        EventCompatibilityPolicy::Backward,
        vec![
            FieldDefinition::new("order_id", "string", true),
            FieldDefinition::new("amount", "number", true),
            FieldDefinition::new("notes", "string", false),
        ],
    );

    let digest1 = registry
        .register_schema(schema_v1)
        .expect("registration should succeed");
    assert!(!digest1.to_hex().is_empty());

    let fetched = registry
        .get_schema("order.created", None)
        .expect("schema should be found");
    assert_eq!(fetched.version, EventSchemaVersion::new(1, 0, 0));
    assert_eq!(fetched.content_digest, digest1);
}

#[test]
fn test_duplicate_version_rejection() {
    let registry = EventContractRegistry::new();
    let schema_v1 = EventSchema::new(
        "user.signup",
        EventSchemaVersion::new(1, 0, 0),
        EventCompatibilityPolicy::Backward,
        vec![FieldDefinition::new("user_id", "string", true)],
    );

    registry
        .register_schema(schema_v1.clone())
        .expect("initial registration succeeds");
    let err = registry
        .register_schema(schema_v1)
        .expect_err("duplicate version must fail");

    assert!(matches!(
        err,
        ContractRegistryError::SchemaAlreadyExists { .. }
    ));
}

#[test]
fn test_backward_compatibility_policy_enforcement() {
    let registry = EventContractRegistry::new();

    // v1.0.0
    let v1 = EventSchema::new(
        "payment.processed",
        EventSchemaVersion::new(1, 0, 0),
        EventCompatibilityPolicy::Backward,
        vec![
            FieldDefinition::new("tx_id", "string", true),
            FieldDefinition::new("amount", "number", true),
        ],
    );
    registry.register_schema(v1).unwrap();

    // Adding an OPTIONAL field in v1.1.0 is Backward compatible -> Allowed
    let v1_1 = EventSchema::new(
        "payment.processed",
        EventSchemaVersion::new(1, 1, 0),
        EventCompatibilityPolicy::Backward,
        vec![
            FieldDefinition::new("tx_id", "string", true),
            FieldDefinition::new("amount", "number", true),
            FieldDefinition::new("currency", "string", false),
        ],
    );
    assert!(registry.register_schema(v1_1).is_ok());

    // Adding a REQUIRED field in v1.2.0 is NOT Backward compatible -> Rejected!
    let v1_2 = EventSchema::new(
        "payment.processed",
        EventSchemaVersion::new(1, 2, 0),
        EventCompatibilityPolicy::Backward,
        vec![
            FieldDefinition::new("tx_id", "string", true),
            FieldDefinition::new("amount", "number", true),
            FieldDefinition::new("currency", "string", false),
            FieldDefinition::new("mandatory_token", "string", true),
        ],
    );
    let err = registry
        .register_schema(v1_2)
        .expect_err("must reject new required field");
    assert!(matches!(
        err,
        ContractRegistryError::IncompatibleSchema { .. }
    ));
}

#[test]
fn test_breaking_policy_only_allowed_on_major_version() {
    let registry = EventContractRegistry::new();

    // v1.0.0
    let v1 = EventSchema::new(
        "inventory.adjusted",
        EventSchemaVersion::new(1, 0, 0),
        EventCompatibilityPolicy::Breaking,
        vec![FieldDefinition::new("sku", "string", true)],
    );
    registry.register_schema(v1).unwrap();

    // Attempting breaking change on minor v1.1.0 -> Rejected
    let v1_1 = EventSchema::new(
        "inventory.adjusted",
        EventSchemaVersion::new(1, 1, 0),
        EventCompatibilityPolicy::Breaking,
        vec![FieldDefinition::new("sku_id", "integer", true)],
    );
    let err = registry
        .register_schema(v1_1)
        .expect_err("breaking policy on minor version must fail");
    assert!(matches!(
        err,
        ContractRegistryError::IncompatibleSchema { .. }
    ));

    // Breaking change on major v2.0.0 -> Allowed
    let v2_0 = EventSchema::new(
        "inventory.adjusted",
        EventSchemaVersion::new(2, 0, 0),
        EventCompatibilityPolicy::Breaking,
        vec![FieldDefinition::new("sku_id", "integer", true)],
    );
    assert!(registry.register_schema(v2_0).is_ok());
}

#[test]
fn test_payload_and_envelope_validation() {
    let registry = EventContractRegistry::new();
    let schema = EventSchema::new(
        "audit.log",
        EventSchemaVersion::new(1, 0, 0),
        EventCompatibilityPolicy::Backward,
        vec![
            FieldDefinition::new("actor", "string", true),
            FieldDefinition::new("action", "string", true),
            FieldDefinition::new("count", "integer", false),
        ],
    );
    registry.register_schema(schema).unwrap();

    // Valid payload
    let valid_payload = json!({
        "actor": "admin",
        "action": "delete_tenant",
        "count": 1
    });
    assert!(registry
        .validate_payload("audit.log", None, &valid_payload)
        .is_ok());

    // Missing required field
    let missing_field = json!({
        "action": "delete_tenant"
    });
    let err1 = registry
        .validate_payload("audit.log", None, &missing_field)
        .expect_err("missing required field must fail");
    assert!(matches!(
        err1,
        ContractRegistryError::PayloadValidationFailed { .. }
    ));

    // Incorrect type
    let invalid_type = json!({
        "actor": 12345, // should be string
        "action": "login"
    });
    let err2 = registry
        .validate_payload("audit.log", None, &invalid_type)
        .expect_err("type mismatch must fail");
    assert!(matches!(
        err2,
        ContractRegistryError::PayloadValidationFailed { .. }
    ));

    // Envelope validation
    let envelope = EventEnvelope::new("audit.log", TenantId::new(), valid_payload);
    assert!(registry.validate_envelope(&envelope, None).is_ok());
}
