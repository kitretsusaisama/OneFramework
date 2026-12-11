//! Application Composition Manifest (`eghil.application/v1`) schema types (`P8.1.1b`).

use std::collections::BTreeMap;

use eghil_foundation::AppError;
use serde::{Deserialize, Serialize};

use crate::extensions::{CustomFieldSpec, ExtensionHook};

pub const ACM_SCHEMA_ID: &str = "eghil.application/v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplicationCompositionManifest {
    pub schema: String,
    pub application: ApplicationMeta,
    pub capabilities: CapabilitiesSpec,
    #[serde(default)]
    pub domain_packs: DomainPacksSpec,
    pub adapters: AdaptersSpec,
    pub security: SecuritySpec,
    #[serde(default)]
    pub runtime: RuntimeSpec,
    #[serde(default)]
    pub secret_references: BTreeMap<String, String>,
    #[serde(default)]
    pub deployment: DeploymentSpec,
    #[serde(default)]
    pub extensions: ExtensionsSpec,
}

impl ApplicationCompositionManifest {
    pub fn parse_toml(raw: &str) -> Result<Self, AppError> {
        toml::from_str(raw).map_err(|e| AppError::validation(format!("invalid ACM manifest: {e}")))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplicationMeta {
    pub id: String,
    pub name: String,
    pub profile: ProfileKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileKind {
    Starter,
    Saas,
    Business,
    Enterprise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityKind {
    Http,
    Validation,
    Persistence,
    Migrations,
    Identity,
    Tenancy,
    Authorization,
    Sessions,
    Audit,
    Limits,
    Workflow,
    Policy,
    Documents,
}

impl CapabilityKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Validation => "validation",
            Self::Persistence => "persistence",
            Self::Migrations => "migrations",
            Self::Identity => "identity",
            Self::Tenancy => "tenancy",
            Self::Authorization => "authorization",
            Self::Sessions => "sessions",
            Self::Audit => "audit",
            Self::Limits => "limits",
            Self::Workflow => "workflow",
            Self::Policy => "policy",
            Self::Documents => "documents",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilitiesSpec {
    pub required: Vec<CapabilityKind>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DomainPacksSpec {
    #[serde(default)]
    pub enabled: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdapterRef {
    pub provider: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdaptersSpec {
    pub persistence: AdapterRef,
    #[serde(default)]
    pub cache: Option<AdapterRef>,
    #[serde(default)]
    pub mail: Option<AdapterRef>,
    #[serde(default)]
    pub storage: Option<AdapterRef>,
    #[serde(default)]
    pub messaging: Option<AdapterRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TenantIsolationMode {
    DatabaseRlsAndApplicationScope,
    QueryScopeOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecuritySpec {
    pub tenant_isolation: TenantIsolationMode,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeSpec {
    #[serde(default)]
    pub routes_bundle: Option<String>,
    #[serde(default)]
    pub policy_bundle: Option<String>,
    #[serde(default)]
    pub config_bundle: Option<String>,
    #[serde(default)]
    pub staleness_deadline_secs: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeploymentSpec {
    #[serde(default)]
    pub topology: Option<String>,
    #[serde(default)]
    pub availability_class: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionsSpec {
    #[serde(default)]
    pub hooks: Vec<ExtensionHook>,
    #[serde(default)]
    pub custom_fields: Vec<CustomFieldSpec>,
}
