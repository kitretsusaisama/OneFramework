use std::collections::{BTreeMap, BTreeSet};

use eghil_foundation::AppError;
use serde::{Deserialize, Serialize};

use crate::contract::{CredentialRotationSpec, OperationSemantics, ResilienceSpec};

fn default_schema_version() -> String {
    "1".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdapterManifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    pub adapter: AdapterMeta,
    pub capabilities: BTreeMap<String, CapabilityValue>,
    pub limits: BTreeMap<String, LimitValue>,
    pub lifecycle: LifecycleSpec,
    pub conformance: ConformanceSpec,
    pub security: SecuritySpec,
    /// Required by schema v2. A `default` operation is the explicit fallback
    /// for operations not separately declared by an adapter.
    #[serde(default)]
    pub operations: BTreeMap<String, OperationSemantics>,
    #[serde(default)]
    pub resilience: Option<ResilienceSpec>,
    #[serde(default)]
    pub credentials: Option<CredentialRotationSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdapterMeta {
    pub id: String,
    pub version: String,
    pub modes: Vec<String>,
    pub implements: Vec<PortImplementation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortImplementation {
    pub port: String,
    pub since: String,
    #[serde(default)]
    pub guarantees: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CapabilityValue {
    Bool(bool),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LimitValue {
    Int(i64),
    Bool(bool),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LifecycleSpec {
    pub drain_secs: u64,
    pub reconnect: String,
    #[serde(default)]
    pub readiness: Option<String>,
    #[serde(default)]
    pub start_timeout_ms: Option<u64>,
    #[serde(default)]
    pub readiness_timeout_ms: Option<u64>,
    #[serde(default)]
    pub health_timeout_ms: Option<u64>,
    #[serde(default)]
    pub drain_timeout_ms: Option<u64>,
    #[serde(default)]
    pub close_timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConformanceSpec {
    pub harness: String,
    pub declared_cases: Vec<String>,
    pub skipped_cases: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecuritySpec {
    pub tenant_isolation: String,
    pub secret_handling: String,
}

impl AdapterManifest {
    pub fn parse_toml(raw: &str) -> Result<Self, AppError> {
        let manifest: Self = toml::from_str(raw)
            .map_err(|e| AppError::validation(format!("adapter manifest parse: {e}")))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Validates identity, claim honesty, and the stronger schema-v2 semantics.
    pub fn validate(&self) -> Result<(), AppError> {
        let fail = |message: String| AppError::validation(message);
        if !matches!(self.schema_version.as_str(), "1" | "2") {
            return Err(fail(format!(
                "unsupported adapter manifest schema_version '{}'",
                self.schema_version
            )));
        }
        if !valid_identifier(&self.adapter.id, 128)
            || self.adapter.version.trim().is_empty()
            || self.adapter.version.len() > 64
        {
            return Err(fail(
                "adapter.id must be a bounded identifier and adapter.version must be non-empty"
                    .into(),
            ));
        }
        if self.adapter.modes.is_empty() {
            return Err(fail("adapter.modes must declare at least one mode".into()));
        }
        validate_unique_strings(&self.adapter.modes, "adapter.modes")?;
        if self
            .adapter
            .modes
            .iter()
            .any(|mode| !valid_identifier(mode, 64))
        {
            return Err(fail(
                "adapter.modes contains an invalid mode identifier".into(),
            ));
        }
        if self.adapter.implements.is_empty() {
            return Err(fail(
                "adapter.implements must declare at least one port".into(),
            ));
        }
        let mut ports = BTreeSet::new();
        for implementation in &self.adapter.implements {
            if !valid_identifier(&implementation.port, 128)
                || implementation.since.trim().is_empty()
                || implementation.since.len() > 64
                || !ports.insert(implementation.port.as_str())
            {
                return Err(fail(
                    "adapter.implements contains an invalid or duplicate port declaration".into(),
                ));
            }
            validate_unique_strings(&implementation.guarantees, "adapter.implements.guarantees")?;
        }
        if self.conformance.harness.trim().is_empty() {
            return Err(fail("conformance.harness must be non-empty".into()));
        }
        validate_unique_strings(
            &self.conformance.declared_cases,
            "conformance.declared_cases",
        )?;
        validate_unique_strings(&self.conformance.skipped_cases, "conformance.skipped_cases")?;
        let declared: BTreeSet<_> = self.conformance.declared_cases.iter().collect();
        if self
            .conformance
            .skipped_cases
            .iter()
            .any(|case| declared.contains(case))
        {
            return Err(fail(
                "a conformance case cannot be both declared and skipped".into(),
            ));
        }
        if self.lifecycle.drain_secs > 900 || self.lifecycle.reconnect.trim().is_empty() {
            return Err(fail(
                "lifecycle drain/reconnect declaration is invalid".into(),
            ));
        }
        if self.security.tenant_isolation.trim().is_empty()
            || self.security.secret_handling.trim().is_empty()
        {
            return Err(fail(
                "security tenant_isolation and secret_handling must be explicit".into(),
            ));
        }
        let has_true_capability = self
            .capabilities
            .values()
            .any(|value| matches!(value, CapabilityValue::Bool(true)));
        for key in self.capabilities.keys() {
            if !valid_identifier(key, 128) {
                return Err(fail(format!("invalid capability key '{key}'")));
            }
        }
        for (key, value) in &self.limits {
            if !valid_identifier(key, 128) {
                return Err(fail(format!("invalid limit key '{key}'")));
            }
            match value {
                LimitValue::Int(number) if *number < 0 => {
                    return Err(fail(format!("limit '{key}' must not be negative")));
                }
                LimitValue::Text(text) if text.trim().is_empty() || text.len() > 256 => {
                    return Err(fail(format!(
                        "limit '{key}' text must be non-empty and at most 256 bytes"
                    )));
                }
                _ => {}
            }
        }
        if self
            .conformance
            .declared_cases
            .iter()
            .chain(self.conformance.skipped_cases.iter())
            .any(|case| !valid_identifier(case, 128))
        {
            return Err(fail("conformance cases must be bounded identifiers".into()));
        }
        if has_true_capability && self.conformance.declared_cases.is_empty() {
            // Findings are cited by id in reviews, exceptions and the claims
            // register, so the message has to carry the id the way the sibling
            // `MNC-P6-2` refusal does. Without it a gate cannot point at the
            // rule it enforces.
            return Err(fail(format!(
                "MNC-P5-3: adapter {} declares true capabilities without conformance.declared_cases",
                self.adapter.id
            )));
        }

        if self.schema_version == "2" {
            if self.operations.is_empty() || !self.operations.contains_key("default") {
                return Err(fail(
                    "schema v2 requires [operations.default] as an explicit fallback contract"
                        .into(),
                ));
            }
            for (name, operation) in &self.operations {
                if !valid_identifier(name, 64) {
                    return Err(fail(format!("invalid operation contract name '{name}'")));
                }
                operation.validate(name).map_err(fail)?;
            }
            let resilience = self
                .resilience
                .as_ref()
                .ok_or_else(|| fail("schema v2 requires [resilience]".into()))?;
            resilience.validate().map_err(fail)?;
            let credentials = self
                .credentials
                .as_ref()
                .ok_or_else(|| fail("schema v2 requires [credentials]".into()))?;
            credentials.validate().map_err(fail)?;
            let readiness = self
                .lifecycle
                .readiness
                .as_deref()
                .ok_or_else(|| fail("schema v2 requires lifecycle.readiness".into()))?;
            if !matches!(readiness, "process" | "dependency-check" | "provider-probe") {
                return Err(fail(
                    "lifecycle.readiness must be process, dependency-check or provider-probe"
                        .into(),
                ));
            }
            let start_timeout = self.lifecycle.start_timeout_ms.unwrap_or(0);
            let readiness_timeout = self.lifecycle.readiness_timeout_ms.unwrap_or(0);
            let health_timeout = self.lifecycle.health_timeout_ms.unwrap_or(0);
            let drain_timeout = self.lifecycle.drain_timeout_ms.unwrap_or(0);
            let close_timeout = self.lifecycle.close_timeout_ms.unwrap_or(0);
            if !(1..=300_000).contains(&start_timeout)
                || !(1..=30_000).contains(&readiness_timeout)
                || !(1..=30_000).contains(&health_timeout)
                || !(1..=900_000).contains(&drain_timeout)
                || !(1..=300_000).contains(&close_timeout)
            {
                return Err(fail("schema v2 lifecycle start/readiness/health/drain/close deadlines are out of bounds".into()));
            }
        }
        Ok(())
    }

    /// Resolves a named operation, falling back only to an explicit `default` contract.
    pub fn operation(&self, name: &str) -> Option<&OperationSemantics> {
        self.operations
            .get(name)
            .or_else(|| self.operations.get("default"))
    }
}

fn valid_identifier(value: &str, max_len: usize) -> bool {
    !value.is_empty()
        && value.len() <= max_len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte) || byte == b'_')
        && value.as_bytes()[0].is_ascii_alphanumeric()
}

fn validate_unique_strings(values: &[String], field: &str) -> Result<(), AppError> {
    let mut seen = BTreeSet::new();
    if values
        .iter()
        .any(|value| value.trim().is_empty() || !seen.insert(value.as_str()))
    {
        return Err(AppError::validation(format!(
            "{field} contains an empty or duplicate value"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_true_capability_with_empty_conformance_cases() {
        let raw = r#"
[adapter]
id = "eghil.test.fake"
version = "0.1.0"
modes = ["memory"]
implements = [{ port = "eghil.port.test", since = "0.1" }]

[capabilities]
durable = true

[limits]
max_pool = 10

[lifecycle]
drain_secs = 5
reconnect = "none"

[conformance]
harness = "test@1"
declared_cases = []
skipped_cases = []

[security]
tenant_isolation = "query-scope"
secret_handling = "never-logged"
"#;
        let err = AdapterManifest::parse_toml(raw).unwrap_err();
        assert!(err.public_message.contains("MNC-P5-3"));
    }

    #[test]
    fn v2_operation_resolution_requires_an_explicit_fallback() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let path = root.join("adapters/eghil-persistence-postgres/adapter.toml");
        let raw = std::fs::read_to_string(path).unwrap();
        let manifest = AdapterManifest::parse_toml(&raw).unwrap();
        assert_eq!(manifest.operation("read"), manifest.operations.get("read"));
        assert_eq!(
            manifest.operation("unmapped_operation"),
            manifest.operations.get("default")
        );
        let mut without_default = manifest.clone();
        without_default.operations.remove("default");
        assert!(without_default.validate().is_err());
    }

    #[test]
    fn rejects_negative_limits_and_unbounded_operation_contracts() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let raw =
            std::fs::read_to_string(root.join("adapters/eghil-cache-memory/adapter.toml")).unwrap();
        let mut manifest = AdapterManifest::parse_toml(&raw).unwrap();
        manifest
            .limits
            .insert("negative_limit".into(), LimitValue::Int(-1));
        assert!(manifest.validate().is_err());
        let mut manifest = AdapterManifest::parse_toml(&raw).unwrap();
        manifest.operations.get_mut("get").unwrap().timeout_ms = 0;
        assert!(manifest.validate().is_err());
    }

    #[test]
    fn schema_files_are_structurally_identical_and_all_adapter_manifests_validate() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let json_raw = std::fs::read_to_string(
            root.join("conformance/schemas/capability-manifest.schema.json"),
        )
        .unwrap();
        let toml_raw = std::fs::read_to_string(
            root.join("conformance/schemas/capability-manifest.schema.toml"),
        )
        .unwrap();
        let json_val: serde_json::Value = serde_json::from_str(&json_raw).unwrap();
        let toml_val: toml::Value = toml::from_str(&toml_raw).unwrap();
        let toml_as_json = serde_json::to_value(toml_val).unwrap();
        assert_eq!(
            json_val, toml_as_json,
            "capability-manifest JSON/TOML schemas must match"
        );

        let adapters_dir = root.join("adapters");
        if !adapters_dir.exists() {
            return;
        }
        let mut count = 0usize;
        for entry in std::fs::read_dir(&adapters_dir).unwrap() {
            let entry = entry.unwrap();
            if !entry.file_type().unwrap().is_dir() {
                continue;
            }
            let manifest_path = entry.path().join("adapter.toml");
            assert!(
                manifest_path.exists(),
                "missing adapter.toml in {}",
                entry.path().display()
            );
            let raw = std::fs::read_to_string(&manifest_path).unwrap();
            let parsed = AdapterManifest::parse_toml(&raw).unwrap_or_else(|e| {
                panic!(
                    "invalid manifest {}: {}",
                    manifest_path.display(),
                    e.public_message
                )
            });
            assert!(!parsed.adapter.id.is_empty());
            count += 1;
        }
        assert!(
            count >= 13,
            "expected at least 13 adapter manifests, got {count}"
        );
    }
}
