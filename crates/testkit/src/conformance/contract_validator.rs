use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContractFieldSpec {
    pub name: String,
    pub is_required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContractSpec {
    pub endpoint: String,
    pub fields: Vec<ContractFieldSpec>,
}

pub struct ContractValidator;

impl ContractValidator {
    pub fn validate_payload(spec: &ContractSpec, payload_keys: &[&str]) -> Result<(), Vec<String>> {
        let mut missing = Vec::new();
        for field in &spec.fields {
            if field.is_required && !payload_keys.contains(&field.name.as_str()) {
                missing.push(field.name.clone());
            }
        }
        if missing.is_empty() {
            Ok(())
        } else {
            Err(missing)
        }
    }
}
