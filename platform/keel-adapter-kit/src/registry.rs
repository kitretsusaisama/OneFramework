//! Cross-domain capability/provider registry over `AdapterManifest` (L14).
//!
//! The one thing no crate had: a single index that answers "who implements this
//! port / advertises this capability?" across every adapter. It indexes the
//! manifests `conformance::load_workspace_manifests` already produces; it does
//! not define a second descriptor.

use crate::manifest::AdapterManifest;
use keel_foundation::AppError;
use std::collections::{BTreeMap, BTreeSet};

/// One provider as seen by the registry — its id, version, and the guarantees
/// it declares per port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderRef {
    pub id: String,
    pub version: String,
    ports: BTreeMap<String, Vec<String>>,
    capabilities: BTreeMap<String, crate::manifest::CapabilityValue>,
}

impl ProviderRef {
    /// The guarantees this provider declares for `port`, if it implements it.
    pub fn guarantees(&self, port: &str) -> Option<&[String]> {
        self.ports.get(port).map(|v| v.as_slice())
    }

    pub fn implements_port(&self, port: &str) -> bool {
        self.ports.contains_key(port)
    }

    /// True iff the provider advertises `capability` as a truthy capability.
    pub fn has_capability(&self, capability: &str) -> bool {
        matches!(
            self.capabilities.get(capability),
            Some(crate::manifest::CapabilityValue::Bool(true))
        )
    }
}

#[derive(Debug, Default)]
pub struct CapabilityRegistry {
    by_id: BTreeMap<String, ProviderRef>,
    by_port: BTreeMap<String, BTreeSet<String>>,   // port -> provider ids
    by_capability: BTreeMap<String, BTreeSet<String>>, // cap -> provider ids
}

impl CapabilityRegistry {
    /// Build the registry, rejecting duplicate adapter ids.
    pub fn from_manifests(manifests: Vec<AdapterManifest>) -> Result<Self, AppError> {
        let mut reg = Self::default();
        for m in manifests {
            let id = m.adapter.id.clone();
            if reg.by_id.contains_key(&id) {
                return Err(AppError::validation(format!(
                    "duplicate adapter id in capability registry: {id}"
                )));
            }
            let ports: BTreeMap<String, Vec<String>> = m
                .adapter
                .implements
                .iter()
                .map(|p| (p.port.clone(), p.guarantees.clone()))
                .collect();
            let provider = ProviderRef {
                id: id.clone(),
                version: m.adapter.version.clone(),
                ports: ports.clone(),
                capabilities: m.capabilities.clone(),
            };
            for port in ports.keys() {
                reg.by_port.entry(port.clone()).or_default().insert(id.clone());
            }
            for (cap, val) in &m.capabilities {
                if matches!(val, crate::manifest::CapabilityValue::Bool(true)) {
                    reg.by_capability.entry(cap.clone()).or_default().insert(id.clone());
                }
            }
            reg.by_id.insert(id, provider);
        }
        Ok(reg)
    }

    pub fn get(&self, id: &str) -> Option<&ProviderRef> {
        self.by_id.get(id)
    }

    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// All providers implementing `port`, in id order.
    pub fn providers_for_port(&self, port: &str) -> Vec<&ProviderRef> {
        self.by_port
            .get(port)
            .map(|ids| ids.iter().filter_map(|id| self.by_id.get(id)).collect())
            .unwrap_or_default()
    }

    /// All providers advertising a truthy `capability`, in id order.
    pub fn providers_with_capability(&self, capability: &str) -> Vec<&ProviderRef> {
        self.by_capability
            .get(capability)
            .map(|ids| ids.iter().filter_map(|id| self.by_id.get(id)).collect())
            .unwrap_or_default()
    }

    /// Convenience: build from the workspace on disk.
    pub fn from_workspace(root: &std::path::Path) -> Result<Self, AppError> {
        Self::from_manifests(crate::conformance::load_workspace_manifests(root)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::AdapterManifest;

    /// Build a valid manifest. Schema v1 keeps the helper minimal: v2 would also
    /// require [operations.default], [resilience], [credentials].
    /// NOTE: a truthy capability requires at least one declared conformance case.
    fn manifest(id: &str, ports: &[(&str, &[&str])], caps: &[(&str, bool)]) -> AdapterManifest {
        let ports_toml: String = ports
            .iter()
            .map(|(p, g)| {
                if g.is_empty() {
                    format!("{{ port = \"{p}\", since = \"1.0\" }}")
                } else {
                    let gl = g.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(", ");
                    format!("{{ port = \"{p}\", since = \"1.0\", guarantees = [{gl}] }}")
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        let caps_toml: String = caps
            .iter()
            .map(|(k, v)| format!("{k} = {v}"))
            .collect::<Vec<_>>()
            .join("\n");
        let raw = format!(
            r#"schema_version = "1"

[adapter]
id = "{id}"
version = "1.0.0"
modes = ["live"]
implements = [{ports_toml}]

[capabilities]
{caps_toml}

[limits]

[lifecycle]
drain_secs = 30
reconnect = "none"

[conformance]
harness = "default@1"
declared_cases = ["basic"]
skipped_cases = []

[security]
tenant_isolation = "none"
secret_handling = "never-logged"
"#
        );
        AdapterManifest::parse_toml(&raw).expect("minimal manifest parses")
    }

    #[test]
    fn indexes_by_port_with_guarantees() {
        let m = manifest(
            "pg",
            &[("keel.port.transaction", &["savepoint", "isolation-levels"])],
            &[("row_level_security", true)],
        );
        let reg = CapabilityRegistry::from_manifests(vec![m]).expect("no duplicates");
        let providers = reg.providers_for_port("keel.port.transaction");
        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].id, "pg");
        assert_eq!(
            providers[0].guarantees("keel.port.transaction"),
            Some(&["savepoint".to_string(), "isolation-levels".to_string()][..])
        );
        assert!(reg.providers_for_port("keel.port.messaging").is_empty());
    }

    #[test]
    fn query_by_capability() {
        let a = manifest("a", &[("keel.port.cache", &[])], &[("ttl", true)]);
        let b = manifest("b", &[("keel.port.cache", &[])], &[("ttl", false)]);
        let reg = CapabilityRegistry::from_manifests(vec![a, b]).unwrap();
        let with_ttl = reg.providers_with_capability("ttl");
        assert_eq!(with_ttl.len(), 1, "only truthy capability counts");
        assert_eq!(with_ttl[0].id, "a");
    }

    #[test]
    fn duplicate_adapter_id_is_rejected() {
        let a = manifest("dup", &[("keel.port.x", &[])], &[]);
        let b = manifest("dup", &[("keel.port.y", &[])], &[]);
        assert!(CapabilityRegistry::from_manifests(vec![a, b]).is_err());
    }

    #[test]
    fn loads_and_indexes_the_real_workspace_adapters() {
        // The repo ships adapters/*/adapter.toml; the registry must index them.
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let workspace_root = manifest_dir
            .ancestors()
            .nth(2) // platform/keel-adapter-kit -> repo root
            .expect("repo root")
            .to_path_buf();
        let reg = CapabilityRegistry::from_workspace(&workspace_root)
            .expect("workspace adapters parse and index");
        assert!(reg.len() >= 10, "expected the shipped adapters, got {}", reg.len());
        // The postgres persistence adapter implements the transaction port.
        let tx = reg.providers_for_port("keel.port.transaction");
        assert!(
            tx.iter().any(|p| p.id == "keel.persistence.postgres"),
            "postgres must implement keel.port.transaction; got {:?}",
            tx.iter().map(|p| &p.id).collect::<Vec<_>>()
        );
    }
}
