//! Tests for KELSON Data Contract & Schema Evolution Engine (P17.4).

use control::catalog::{SchemaChange, SchemaCompatibility, SchemaEvolutionEngine};
use kernel::data::schema::{DataField, DataFieldType, DataSchemaDefinition};
use kernel::data::DataSchemaVersion;

#[test]
fn test_schema_backward_compatible_addition() {
    let v1 = DataSchemaDefinition::new(
        "orders",
        DataSchemaVersion::new(1, 0, 0),
        vec![
            DataField::new("id", DataFieldType::Int64, false),
            DataField::new("amount", DataFieldType::Float64, false),
        ],
    );

    // Adding an optional field is backward compatible
    let v2 = DataSchemaDefinition::new(
        "orders",
        DataSchemaVersion::new(1, 1, 0),
        vec![
            DataField::new("id", DataFieldType::Int64, false),
            DataField::new("amount", DataFieldType::Float64, false),
            DataField::new("notes", DataFieldType::String, true),
        ],
    );

    let (compat, changes) = SchemaEvolutionEngine::evaluate_compatibility(&v1, &v2);
    assert_eq!(compat, SchemaCompatibility::Backward);
    assert_eq!(changes.len(), 1);
    match &changes[0] {
        SchemaChange::FieldAdded { name, nullable } => {
            assert_eq!(name, "notes");
            assert!(*nullable);
        }
        _ => panic!("Expected FieldAdded"),
    }
}

#[test]
fn test_schema_breaking_changes() {
    let base = DataSchemaDefinition::new(
        "users",
        DataSchemaVersion::new(1, 0, 0),
        vec![
            DataField::new("id", DataFieldType::Int64, false),
            DataField::new("email", DataFieldType::String, false),
            DataField::new("bio", DataFieldType::String, true),
        ],
    );

    // 1. Removing a field is breaking
    let removed = DataSchemaDefinition::new(
        "users",
        DataSchemaVersion::new(2, 0, 0),
        vec![
            DataField::new("id", DataFieldType::Int64, false),
            DataField::new("email", DataFieldType::String, false),
        ],
    );
    let (compat, _) = SchemaEvolutionEngine::evaluate_compatibility(&base, &removed);
    assert_eq!(compat, SchemaCompatibility::Breaking);

    // 2. Changing field type is breaking
    let type_changed = DataSchemaDefinition::new(
        "users",
        DataSchemaVersion::new(2, 0, 0),
        vec![
            DataField::new("id", DataFieldType::String, false), // changed from Int64
            DataField::new("email", DataFieldType::String, false),
            DataField::new("bio", DataFieldType::String, true),
        ],
    );
    let (compat, _) = SchemaEvolutionEngine::evaluate_compatibility(&base, &type_changed);
    assert_eq!(compat, SchemaCompatibility::Breaking);

    // 3. Adding a required field without a default is breaking
    let non_null_added = DataSchemaDefinition::new(
        "users",
        DataSchemaVersion::new(2, 0, 0),
        vec![
            DataField::new("id", DataFieldType::Int64, false),
            DataField::new("email", DataFieldType::String, false),
            DataField::new("bio", DataFieldType::String, true),
            DataField::new("country", DataFieldType::String, false), // Non-nullable
        ],
    );
    let (compat, _) = SchemaEvolutionEngine::evaluate_compatibility(&base, &non_null_added);
    assert_eq!(compat, SchemaCompatibility::Breaking);
}
