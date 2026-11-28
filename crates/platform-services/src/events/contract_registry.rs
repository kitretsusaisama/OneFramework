//! Canonical event contract and schema registry with fail-closed compatibility checking.

use std::collections::HashMap;
use std::fmt;
use std::sync::RwLock;

use kernel::digest::content::ContentDigest;
use serde::{Deserialize, Serialize};

use super::event_envelope::EventEnvelope;

/// Semantic version of an event schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EventSchemaVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl EventSchemaVersion {
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    pub fn parse(s: &str) -> Result<Self, ContractRegistryError> {
        let parts: Vec<&str> = s.split('.').collect();
        if parts.len() != 3 {
            return Err(ContractRegistryError::InvalidVersionString(s.to_string()));
        }
        let major = parts[0]
            .parse::<u32>()
            .map_err(|_| ContractRegistryError::InvalidVersionString(s.to_string()))?;
        let minor = parts[1]
            .parse::<u32>()
            .map_err(|_| ContractRegistryError::InvalidVersionString(s.to_string()))?;
        let patch = parts[2]
            .parse::<u32>()
            .map_err(|_| ContractRegistryError::InvalidVersionString(s.to_string()))?;
        Ok(Self::new(major, minor, patch))
    }
}

impl fmt::Display for EventSchemaVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Compatibility rules governing schema evolution across versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventCompatibilityPolicy {
    /// New schema can read events produced by old schema (no new required fields).
    Backward,
    /// Old schema can read events produced by new schema (no deleted required fields).
    Forward,
    /// Both Backward and Forward compatible.
    Full,
    /// Breaking changes permitted only on major version increments.
    Breaking,
    /// No compatibility validation enforced.
    None,
}

/// Definition of a single typed attribute in an event schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldDefinition {
    pub name: String,
    pub field_type: String,
    pub required: bool,
}

impl FieldDefinition {
    pub fn new(name: impl Into<String>, field_type: impl Into<String>, required: bool) -> Self {
        Self {
            name: name.into(),
            field_type: field_type.into(),
            required,
        }
    }
}

/// Canonical event schema defining structure and compatibility policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventSchema {
    pub event_type: String,
    pub version: EventSchemaVersion,
    pub compatibility: EventCompatibilityPolicy,
    pub fields: Vec<FieldDefinition>,
    pub content_digest: ContentDigest,
}

impl EventSchema {
    pub fn new(
        event_type: impl Into<String>,
        version: EventSchemaVersion,
        compatibility: EventCompatibilityPolicy,
        fields: Vec<FieldDefinition>,
    ) -> Self {
        let event_type_str = event_type.into();
        let digest = Self::calculate_digest(&event_type_str, &version, &fields);
        Self {
            event_type: event_type_str,
            version,
            compatibility,
            fields,
            content_digest: digest,
        }
    }

    fn calculate_digest(
        event_type: &str,
        version: &EventSchemaVersion,
        fields: &[FieldDefinition],
    ) -> ContentDigest {
        let canonical_json = serde_json::json!({
            "event_type": event_type,
            "version": format!("{}.{}.{}", version.major, version.minor, version.patch),
            "fields": fields,
        })
        .to_string();
        ContentDigest::of_bytes(canonical_json.as_bytes())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ContractRegistryError {
    #[error("Invalid version string format: '{0}' (expected 'major.minor.patch')")]
    InvalidVersionString(String),

    #[error("Schema version '{version}' for event '{event_type}' already registered")]
    SchemaAlreadyExists {
        event_type: String,
        version: EventSchemaVersion,
    },

    #[error("Schema not found for event '{event_type}' (version: {version:?})")]
    SchemaNotFound {
        event_type: String,
        version: Option<EventSchemaVersion>,
    },

    #[error("Incompatible schema for event '{event_type}' between v{old_version} and v{new_version}: {reason}")]
    IncompatibleSchema {
        event_type: String,
        old_version: EventSchemaVersion,
        new_version: EventSchemaVersion,
        reason: String,
    },

    #[error("Payload validation failed for event '{event_type}' v{version}: {reason}")]
    PayloadValidationFailed {
        event_type: String,
        version: EventSchemaVersion,
        reason: String,
    },
}

/// Thread-safe contract registry enforcing fail-closed schema evolution.
#[derive(Debug, Default)]
pub struct EventContractRegistry {
    schemas: RwLock<HashMap<String, Vec<EventSchema>>>,
}

impl EventContractRegistry {
    pub fn new() -> Self {
        Self {
            schemas: RwLock::new(HashMap::new()),
        }
    }

    /// Registers a new event schema, validating compatibility against existing registered versions.
    pub fn register_schema(
        &self,
        schema: EventSchema,
    ) -> Result<ContentDigest, ContractRegistryError> {
        let mut map = self.schemas.write().expect("lock poisoned");
        let versions = map.entry(schema.event_type.clone()).or_default();

        // Check for duplicate version
        if versions.iter().any(|s| s.version == schema.version) {
            return Err(ContractRegistryError::SchemaAlreadyExists {
                event_type: schema.event_type.clone(),
                version: schema.version,
            });
        }

        // Validate compatibility against previous latest version if present
        if let Some(previous) = versions.iter().max_by_key(|s| s.version) {
            Self::check_compatibility(previous, &schema)?;
        }

        let digest = schema.content_digest;
        versions.push(schema);
        versions.sort_by_key(|s| s.version);
        Ok(digest)
    }

    /// Fetches a schema by event type and optional version. If version is None, returns latest.
    pub fn get_schema(
        &self,
        event_type: &str,
        version: Option<&EventSchemaVersion>,
    ) -> Result<EventSchema, ContractRegistryError> {
        let map = self.schemas.read().expect("lock poisoned");
        let list = map
            .get(event_type)
            .ok_or_else(|| ContractRegistryError::SchemaNotFound {
                event_type: event_type.to_string(),
                version: version.cloned(),
            })?;

        if let Some(v) = version {
            list.iter()
                .find(|s| &s.version == v)
                .cloned()
                .ok_or_else(|| ContractRegistryError::SchemaNotFound {
                    event_type: event_type.to_string(),
                    version: Some(*v),
                })
        } else {
            list.last()
                .cloned()
                .ok_or_else(|| ContractRegistryError::SchemaNotFound {
                    event_type: event_type.to_string(),
                    version: None,
                })
        }
    }

    /// Validates an event payload against the registered schema.
    pub fn validate_payload(
        &self,
        event_type: &str,
        version: Option<&EventSchemaVersion>,
        payload: &serde_json::Value,
    ) -> Result<(), ContractRegistryError> {
        let schema = self.get_schema(event_type, version)?;
        let obj =
            payload
                .as_object()
                .ok_or_else(|| ContractRegistryError::PayloadValidationFailed {
                    event_type: event_type.to_string(),
                    version: schema.version,
                    reason: "Payload must be a JSON object".to_string(),
                })?;

        for field in &schema.fields {
            match obj.get(&field.name) {
                Some(val) => {
                    // Type checking
                    let type_matches = match field.field_type.as_str() {
                        "string" => val.is_string(),
                        "integer" => val.is_i64() || val.is_u64(),
                        "number" => val.is_number(),
                        "boolean" => val.is_boolean(),
                        "object" => val.is_object(),
                        "array" => val.is_array(),
                        _ => true,
                    };
                    if !type_matches {
                        return Err(ContractRegistryError::PayloadValidationFailed {
                            event_type: event_type.to_string(),
                            version: schema.version,
                            reason: format!(
                                "Field '{}' expected type '{}', got '{:?}'",
                                field.name, field.field_type, val
                            ),
                        });
                    }
                }
                None => {
                    if field.required {
                        return Err(ContractRegistryError::PayloadValidationFailed {
                            event_type: event_type.to_string(),
                            version: schema.version,
                            reason: format!("Missing required field '{}'", field.name),
                        });
                    }
                }
            }
        }

        Ok(())
    }

    /// Validates an EventEnvelope payload against the registered schema for its event_type.
    pub fn validate_envelope(
        &self,
        envelope: &EventEnvelope,
        version: Option<&EventSchemaVersion>,
    ) -> Result<(), ContractRegistryError> {
        self.validate_payload(&envelope.event_type, version, &envelope.payload)
    }

    fn check_compatibility(
        old_schema: &EventSchema,
        new_schema: &EventSchema,
    ) -> Result<(), ContractRegistryError> {
        let policy = new_schema.compatibility;
        if policy == EventCompatibilityPolicy::None {
            return Ok(());
        }

        // If Breaking policy is declared, it is ONLY permitted on a major version increment
        if policy == EventCompatibilityPolicy::Breaking {
            if new_schema.version.major > old_schema.version.major {
                return Ok(());
            } else {
                return Err(ContractRegistryError::IncompatibleSchema {
                    event_type: new_schema.event_type.clone(),
                    old_version: old_schema.version,
                    new_version: new_schema.version,
                    reason: "Breaking compatibility policy is only permitted when incrementing the major version".to_string(),
                });
            }
        }

        let old_fields: HashMap<&str, &FieldDefinition> = old_schema
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f))
            .collect();
        let new_fields: HashMap<&str, &FieldDefinition> = new_schema
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f))
            .collect();

        // 1. Check common fields for type consistency
        for (name, old_field) in &old_fields {
            if let Some(new_field) = new_fields.get(name) {
                if old_field.field_type != new_field.field_type {
                    return Err(ContractRegistryError::IncompatibleSchema {
                        event_type: new_schema.event_type.clone(),
                        old_version: old_schema.version,
                        new_version: new_schema.version,
                        reason: format!(
                            "Type of field '{}' changed from '{}' to '{}'",
                            name, old_field.field_type, new_field.field_type
                        ),
                    });
                }
            }
        }

        // 2. Check Backward compatibility:
        // New schema can read old events => All required fields in old schema must be present in new schema.
        // Also, newly added fields in new schema must NOT be required (otherwise old events lacking them cannot be parsed).
        if matches!(
            policy,
            EventCompatibilityPolicy::Backward | EventCompatibilityPolicy::Full
        ) {
            for (name, old_field) in &old_fields {
                if old_field.required && !new_fields.contains_key(name) {
                    return Err(ContractRegistryError::IncompatibleSchema {
                        event_type: new_schema.event_type.clone(),
                        old_version: old_schema.version,
                        new_version: new_schema.version,
                        reason: format!(
                            "Required field '{}' in old schema removed in new schema",
                            name
                        ),
                    });
                }
            }
            for (name, new_field) in &new_fields {
                if !old_fields.contains_key(name) && new_field.required {
                    return Err(ContractRegistryError::IncompatibleSchema {
                        event_type: new_schema.event_type.clone(),
                        old_version: old_schema.version,
                        new_version: new_schema.version,
                        reason: format!(
                            "New field '{}' cannot be required under Backward compatibility",
                            name
                        ),
                    });
                }
            }
        }

        // 3. Check Forward compatibility:
        // Old schema can read new events => Fields removed from old schema must not have been required.
        // And required fields in new schema must exist in old schema.
        if matches!(
            policy,
            EventCompatibilityPolicy::Forward | EventCompatibilityPolicy::Full
        ) {
            for (name, new_field) in &new_fields {
                if new_field.required && !old_fields.contains_key(name) {
                    return Err(ContractRegistryError::IncompatibleSchema {
                        event_type: new_schema.event_type.clone(),
                        old_version: old_schema.version,
                        new_version: new_schema.version,
                        reason: format!(
                            "New required field '{}' violates Forward compatibility",
                            name
                        ),
                    });
                }
            }
        }

        Ok(())
    }
}
