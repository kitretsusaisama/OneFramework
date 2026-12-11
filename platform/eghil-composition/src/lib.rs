//! # eghil-composition
//! Application Composition Manifest (`eghil.application/v1`), deterministic
//! pure resolver (`MNC-P8-1`), C0-C5 extension/override precedence (`MNC-P8-2`),
//! and 5 typed delta graphs + explainable planner (`MNC-P8-3`, `P8`).

pub mod delta;
pub mod extensions;
pub mod profiles;
pub mod resolver;
pub mod schema;

pub use delta::{
    plan_delta, CompatibilityGraph, CompileGraph, CompileNode, DeltaAction, DeltaPlan, DeltaStep,
    DeploymentGraph, DomainGraph, RuntimeGraph,
};
pub use extensions::{
    resolve_extensions, CustomFieldSpec, ExtensionHook, ExtensionStage, PrecedenceLevel,
    PrecedenceTrace,
};
pub use profiles::{business_manifest, enterprise_manifest, saas_manifest, starter_manifest};
pub use resolver::{
    load_workspace_manifests_or_empty, resolve, to_application_plan, CapabilityCatalog,
    CompositionLock, Conflict, ResolvedGraph,
};
pub use schema::{
    AdapterRef, AdaptersSpec, ApplicationCompositionManifest, ApplicationMeta, CapabilitiesSpec,
    CapabilityKind, DeploymentSpec, DomainPacksSpec, ExtensionsSpec, ProfileKind, RuntimeSpec,
    SecuritySpec, TenantIsolationMode, ACM_SCHEMA_ID,
};
