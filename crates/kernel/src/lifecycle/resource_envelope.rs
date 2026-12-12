//! Dynamic resource envelope for declarative runtime resources (ADR 0051 / KDEF).

use crate::digest::ContentDigest;
use crate::identity::{ActorId, TenantId};
use crate::version::SemVer;
use serde::{Deserialize, Serialize};

/// Dynamic trust tier classifying execution semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TrustTier {
    /// D0: Configuration, feature flags, route maps, tenant overlays.
    D0TypedData,
    /// D1: Policy rules, decision tables, validation constraints, workflows.
    D1ConstrainedPlan,
    /// D2: Signed WASM components under default-deny host capability boundaries.
    D2SandboxedComponent,
    /// D3: Native Rust handlers and framework implementations requiring compilation.
    D3NativeCompiled,
}

/// Dynamic resource kind supported by the KDEF fabric.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DynamicResourceKind {
    Configuration,
    FeatureFlag,
    RouteManifest,
    PolicyBundle,
    WorkflowDefinition,
    WasmExtension,
    TenantOverlay,
}

/// Scope context defining resource inheritance and multi-tenant partitioning.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ResourceScope {
    Platform,
    Deployment(String),
    Region(String),
    Environment(String),
    Application(String),
    Tenant(TenantId),
    LegalEntity { tenant: TenantId, entity_id: String },
    Branch { tenant: TenantId, branch_id: String },
}

/// Declared dependency relationship between runtime resources.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceDependency {
    pub name: String,
    pub kind: DynamicResourceKind,
    pub version_req: String,
    pub required: bool,
}

/// Uniform typed envelope carried by every dynamic resource in KDEF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamicResourceEnvelope {
    pub resource_id: String,
    pub resource_kind: DynamicResourceKind,
    pub trust_tier: TrustTier,
    pub scope: ResourceScope,
    pub schema_version: SemVer,
    pub revision: u64,
    pub content_digest: ContentDigest,
    pub dependencies: Vec<ResourceDependency>,
    pub owner: ActorId,
    pub active: bool,
}

impl DynamicResourceEnvelope {
    /// A resource envelope's dimensions ARE its parameter list - id, kind,
    /// trust tier, scope, schema version, revision, content digest and owner.
    /// A builder here would only restate the fields, and this is constructed
    /// once per envelope rather than in a loop, so the arity is deliberate.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        resource_id: impl Into<String>,
        resource_kind: DynamicResourceKind,
        trust_tier: TrustTier,
        scope: ResourceScope,
        schema_version: SemVer,
        revision: u64,
        content_digest: ContentDigest,
        owner: ActorId,
    ) -> Self {
        Self {
            resource_id: resource_id.into(),
            resource_kind,
            trust_tier,
            scope,
            schema_version,
            revision,
            content_digest,
            dependencies: Vec::new(),
            owner,
            active: true,
        }
    }

    pub fn with_dependency(mut self, dependency: ResourceDependency) -> Self {
        self.dependencies.push(dependency);
        self
    }
}
