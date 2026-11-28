//! Data schema definitions and typed fields for KELSON Data Fabric (P17.1).

use crate::data::classification::DataClassification;
use crate::data::identity::DataSchemaVersion;
use serde::{Deserialize, Serialize};

/// Supported field types in the KELSON canonical data model.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DataFieldType {
    Boolean,
    Int32,
    Int64,
    Float64,
    String,
    Timestamp,
    Bytes,
    Json,
    List(Box<DataFieldType>),
    Struct(Vec<DataField>),
}

/// A strongly typed field definition within a schema.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DataField {
    pub name: String,
    pub field_type: DataFieldType,
    pub nullable: bool,
    pub classification: DataClassification,
    pub description: Option<String>,
}

impl DataField {
    pub fn new(name: impl Into<String>, field_type: DataFieldType, nullable: bool) -> Self {
        Self {
            name: name.into(),
            field_type,
            nullable,
            classification: DataClassification::Internal,
            description: None,
        }
    }

    pub fn with_classification(mut self, classification: DataClassification) -> Self {
        self.classification = classification;
        self
    }

    pub fn with_description(mut self, desc: impl Into<String>) -> Self {
        self.description = Some(desc.into());
        self
    }
}

/// A complete schema definition for a dataset or data product.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataSchemaDefinition {
    pub name: String,
    pub version: DataSchemaVersion,
    pub fields: Vec<DataField>,
    pub primary_key: Vec<String>,
}

impl DataSchemaDefinition {
    pub fn new(
        name: impl Into<String>,
        version: DataSchemaVersion,
        fields: Vec<DataField>,
    ) -> Self {
        Self {
            name: name.into(),
            version,
            fields,
            primary_key: Vec::new(),
        }
    }

    pub fn with_primary_key(mut self, pk: Vec<String>) -> Self {
        self.primary_key = pk;
        self
    }

    pub fn field(&self, name: &str) -> Option<&DataField> {
        self.fields.iter().find(|f| f.name == name)
    }

    pub fn highest_classification(&self) -> DataClassification {
        self.fields
            .iter()
            .map(|f| f.classification)
            .max()
            .unwrap_or(DataClassification::Public)
    }
}
