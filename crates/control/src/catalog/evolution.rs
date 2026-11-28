//! Data Contract and Schema Evolution Engine (P17.4).

use kernel::data::schema::DataSchemaDefinition;
use serde::{Deserialize, Serialize};

/// Classification of schema evolution compatibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SchemaCompatibility {
    /// Fully backward and forward compatible.
    Full,
    /// New schema can read old data (backward compatible).
    Backward,
    /// Old schema can read new data (forward compatible).
    Forward,
    /// Incompatible breaking change requiring migration or version bump.
    Breaking,
}

/// Granular change detected between two schema versions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SchemaChange {
    FieldAdded {
        name: String,
        nullable: bool,
    },
    FieldRemoved {
        name: String,
    },
    FieldTypeChanged {
        name: String,
        old_type: String,
        new_type: String,
    },
    NullabilityChanged {
        name: String,
        was_nullable: bool,
        now_nullable: bool,
    },
}

/// Engine evaluating schema compatibility rules across versions.
pub struct SchemaEvolutionEngine;

impl SchemaEvolutionEngine {
    /// Compare two schema definitions and determine compatibility along with detailed changes.
    pub fn evaluate_compatibility(
        old_schema: &DataSchemaDefinition,
        new_schema: &DataSchemaDefinition,
    ) -> (SchemaCompatibility, Vec<SchemaChange>) {
        let mut changes = Vec::new();
        let mut has_breaking = false;

        // Check for removed or modified fields
        for old_field in &old_schema.fields {
            if let Some(new_field) = new_schema.field(&old_field.name) {
                if old_field.field_type != new_field.field_type {
                    changes.push(SchemaChange::FieldTypeChanged {
                        name: old_field.name.clone(),
                        old_type: format!("{:?}", old_field.field_type),
                        new_type: format!("{:?}", new_field.field_type),
                    });
                    has_breaking = true;
                } else if old_field.nullable != new_field.nullable {
                    changes.push(SchemaChange::NullabilityChanged {
                        name: old_field.name.clone(),
                        was_nullable: old_field.nullable,
                        now_nullable: new_field.nullable,
                    });
                    // Changing from nullable to non-nullable is breaking for old records
                    if old_field.nullable && !new_field.nullable {
                        has_breaking = true;
                    }
                }
            } else {
                // Field removal is a breaking change for existing consumers
                changes.push(SchemaChange::FieldRemoved {
                    name: old_field.name.clone(),
                });
                has_breaking = true;
            }
        }

        // Check for added fields
        for new_field in &new_schema.fields {
            if old_schema.field(&new_field.name).is_none() {
                changes.push(SchemaChange::FieldAdded {
                    name: new_field.name.clone(),
                    nullable: new_field.nullable,
                });
                // Adding a non-nullable field without a default is a breaking change
                if !new_field.nullable {
                    has_breaking = true;
                }
            }
        }

        if changes.is_empty() {
            (SchemaCompatibility::Full, changes)
        } else if has_breaking {
            (SchemaCompatibility::Breaking, changes)
        } else {
            (SchemaCompatibility::Backward, changes)
        }
    }
}
