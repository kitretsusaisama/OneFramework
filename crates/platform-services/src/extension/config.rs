//! Extension Configuration and Secret Mediation (P18.10).

use kernel::extension::ExtensionId;
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Configuration entry value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConfigValue {
    Text(String),
    Number(i64),
    Flag(bool),
}

/// Tenant-scoped configuration spec for an extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionConfigSpec {
    pub extension_id: ExtensionId,
    pub tenant_id: Option<TenantId>,
    pub entries: HashMap<String, ConfigValue>,
    pub secret_keys: HashSet<String>,
}

/// Mediator managing configuration access, tenant overlays, and secret redaction.
pub struct ExtensionConfigMediator {
    configs: HashMap<(ExtensionId, Option<TenantId>), ExtensionConfigSpec>,
}

impl ExtensionConfigMediator {
    pub fn new() -> Self {
        Self {
            configs: HashMap::new(),
        }
    }

    pub fn set_config(&mut self, spec: ExtensionConfigSpec) {
        let key = (spec.extension_id.clone(), spec.tenant_id);
        self.configs.insert(key, spec);
    }

    /// Retrieve redacted configuration view for diagnostics/telemetry.
    /// Invariant: Sensitive secret keys are redacted to prevent leakage.
    pub fn get_redacted_view(
        &self,
        ext_id: &ExtensionId,
        tenant_id: Option<&TenantId>,
    ) -> HashMap<String, String> {
        let key = (ext_id.clone(), tenant_id.copied());
        if let Some(cfg) = self.configs.get(&key) {
            let mut view = HashMap::new();
            for (k, val) in &cfg.entries {
                if cfg.secret_keys.contains(k) {
                    view.insert(k.clone(), "[REDACTED]".to_string());
                } else {
                    let s = match val {
                        ConfigValue::Text(t) => t.clone(),
                        ConfigValue::Number(n) => n.to_string(),
                        ConfigValue::Flag(b) => b.to_string(),
                    };
                    view.insert(k.clone(), s);
                }
            }
            view
        } else {
            HashMap::new()
        }
    }
}

impl Default for ExtensionConfigMediator {
    fn default() -> Self {
        Self::new()
    }
}
