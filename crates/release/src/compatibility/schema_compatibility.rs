use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompatibilityMode {
    Backward,
    Forward,
    Full,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MigrationPhase {
    Expand,
    Contract,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SchemaEvolutionError {
    #[error("Destructive field removal '{field}' forbidden during Expand phase")]
    DestructiveFieldRemoval { field: String },

    #[error(
        "Field '{field}' required by active generation '{generation_id}' cannot be contracted"
    )]
    ActiveGenerationDependency {
        generation_id: String,
        field: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaDefinition {
    pub name: String,
    pub version: u32,
    pub fields: Vec<String>,
}

pub struct SchemaCompatibilityChecker;

impl SchemaCompatibilityChecker {
    pub fn check(
        old_schema: &SchemaDefinition,
        new_schema: &SchemaDefinition,
        mode: CompatibilityMode,
    ) -> bool {
        match mode {
            CompatibilityMode::None => true,
            CompatibilityMode::Backward => {
                // New schema must contain all old fields
                old_schema
                    .fields
                    .iter()
                    .all(|f| new_schema.fields.contains(f))
            }
            CompatibilityMode::Forward => {
                // Old schema must contain all new fields
                new_schema
                    .fields
                    .iter()
                    .all(|f| old_schema.fields.contains(f))
            }
            CompatibilityMode::Full => {
                Self::check(old_schema, new_schema, CompatibilityMode::Backward)
                    && Self::check(old_schema, new_schema, CompatibilityMode::Forward)
            }
        }
    }

    /// Validates that an expansion migration preserves backward compatibility for the currently active generation.
    pub fn validate_expand_phase(
        active_schema: &SchemaDefinition,
        expanded_schema: &SchemaDefinition,
    ) -> Result<(), SchemaEvolutionError> {
        for old_field in &active_schema.fields {
            if !expanded_schema.fields.contains(old_field) {
                return Err(SchemaEvolutionError::DestructiveFieldRemoval {
                    field: old_field.clone(),
                });
            }
        }
        Ok(())
    }

    /// Validates that a contract migration can only drop fields if no in-flight generation requires them.
    pub fn validate_contract_phase(
        contracted_schema: &SchemaDefinition,
        active_generations_required_fields: &[(String, Vec<String>)],
    ) -> Result<(), SchemaEvolutionError> {
        for (gen_id, req_fields) in active_generations_required_fields {
            for req in req_fields {
                if !contracted_schema.fields.contains(req) {
                    return Err(SchemaEvolutionError::ActiveGenerationDependency {
                        generation_id: gen_id.clone(),
                        field: req.clone(),
                    });
                }
            }
        }
        Ok(())
    }
}
