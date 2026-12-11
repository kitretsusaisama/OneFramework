//! Semantic delta planning and path classification.

use std::path::Path;

use kernel::lifecycle::{DynamicResourceEnvelope, TrustTier};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::graph::{ResourceTopologySnapshot, TopologyError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SemanticChangeClass {
    RuntimeData,
    ConstrainedPlan,
    SandboxedComponent,
    NativeCompiled,
    Documentation,
    Unknown,
}

pub struct SemanticChangeClassifier;

impl SemanticChangeClassifier {
    pub fn classify_path(path: &Path) -> SemanticChangeClass {
        let normalized = path
            .to_string_lossy()
            .replace('\\', "/")
            .to_ascii_lowercase();
        let components: Vec<&str> = normalized
            .split('/')
            .filter(|component| !component.is_empty())
            .collect();
        let file = components.last().copied().unwrap_or("");
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        // Executable/build inputs take precedence over directory names. A Rust
        // file under `policies/` is still native code and can never be granted
        // a zero-rebuild classification by its parent directory.
        let native_extensions = [
            "rs", "c", "cc", "cpp", "cxx", "h", "hh", "hpp", "go", "java", "kt", "kts", "swift",
            "m", "mm", "py", "js", "jsx", "ts", "tsx", "php", "rb", "sh", "ps1", "bat", "cmd",
        ];
        let native_files = [
            "cargo.toml",
            "cargo.lock",
            "build.rs",
            "rust-toolchain.toml",
            "makefile",
            "justfile",
            "cmakelists.txt",
            "build.gradle",
            "settings.gradle",
            "package.json",
            "package-lock.json",
            "pnpm-lock.yaml",
            "yarn.lock",
            "dockerfile",
        ];
        if native_extensions.contains(&extension.as_str()) || native_files.contains(&file) {
            return SemanticChangeClass::NativeCompiled;
        }

        if ["md", "rst", "txt", "adoc"].contains(&extension.as_str()) {
            return SemanticChangeClass::Documentation;
        }
        // Directory names such as `workflows/` are common in CI and deployment
        // trees. Those files control build/release execution, not runtime-loaded
        // workflow definitions. Do not grant a no-rebuild tier by a coincidental
        // directory name inside repository tooling or a compiled crate.
        let build_owned_dirs = [
            ".github",
            ".gitlab",
            ".circleci",
            ".buildkite",
            "ci",
            "pipelines",
            "deploy",
            "deployment",
            "infra",
            "infrastructure",
            "terraform",
            "helm",
            "k8s",
            "kubernetes",
            "scripts",
            "xtask",
            "crates",
            "platform",
        ];
        if components
            .iter()
            .any(|component| build_owned_dirs.contains(component))
        {
            return SemanticChangeClass::NativeCompiled;
        }
        if extension == "wasm" {
            return SemanticChangeClass::SandboxedComponent;
        }

        let constrained_dirs = [
            "workflow",
            "workflows",
            "policy",
            "policies",
            "rules",
            "decision-tables",
        ];
        if components
            .iter()
            .any(|component| constrained_dirs.contains(component))
        {
            return if ["json", "yaml", "yml", "toml"].contains(&extension.as_str()) {
                SemanticChangeClass::ConstrainedPlan
            } else {
                SemanticChangeClass::Unknown
            };
        }

        let data_dirs = [
            "config",
            "configs",
            "resources",
            "manifests",
            "routes",
            "features",
            "tenants",
            "tenant-overlays",
            "runtime-data",
            "runtime",
            "modules",
            "components",
        ];
        if components
            .iter()
            .any(|component| data_dirs.contains(component))
            && ["json", "yaml", "yml", "toml"].contains(&extension.as_str())
        {
            return SemanticChangeClass::RuntimeData;
        }

        SemanticChangeClass::Unknown
    }

    pub fn is_zero_rebuild(class: SemanticChangeClass) -> bool {
        matches!(
            class,
            SemanticChangeClass::RuntimeData
                | SemanticChangeClass::ConstrainedPlan
                | SemanticChangeClass::SandboxedComponent
                | SemanticChangeClass::Documentation
        )
    }

    pub fn to_trust_tier(class: SemanticChangeClass) -> Option<TrustTier> {
        match class {
            SemanticChangeClass::RuntimeData => Some(TrustTier::D0TypedData),
            SemanticChangeClass::ConstrainedPlan => Some(TrustTier::D1ConstrainedPlan),
            SemanticChangeClass::SandboxedComponent => Some(TrustTier::D2SandboxedComponent),
            SemanticChangeClass::NativeCompiled | SemanticChangeClass::Unknown => {
                Some(TrustTier::D3NativeCompiled)
            }
            SemanticChangeClass::Documentation => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceChange {
    pub resource_id: String,
    pub before: Option<DynamicResourceEnvelope>,
    pub after: Option<DynamicResourceEnvelope>,
    pub trust_tier: Option<TrustTier>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeltaPlan {
    pub changes: Vec<ResourceChange>,
    pub is_zero_rebuild: bool,
    pub requires_native_build: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DeltaPlanError {
    #[error("base topology is invalid: {0}")]
    InvalidBase(#[from] TopologyError),
    #[error("candidate topology is invalid: {0}")]
    InvalidCandidate(TopologyError),
    #[error("resource `{resource}` declares trust tier {declared:?}, but kind {kind:?} requires at least {required:?}")]
    InsufficientTrustTier {
        resource: String,
        kind: kernel::lifecycle::DynamicResourceKind,
        declared: TrustTier,
        required: TrustTier,
    },
}

pub struct DeltaEngine;

impl DeltaEngine {
    pub fn plan(
        base: &ResourceTopologySnapshot,
        candidate: &ResourceTopologySnapshot,
    ) -> Result<DeltaPlan, DeltaPlanError> {
        base.validate()?;
        candidate
            .validate()
            .map_err(DeltaPlanError::InvalidCandidate)?;
        for resource in candidate.resources().values() {
            let required = match resource.resource_kind {
                kernel::lifecycle::DynamicResourceKind::Configuration
                | kernel::lifecycle::DynamicResourceKind::FeatureFlag
                | kernel::lifecycle::DynamicResourceKind::RouteManifest
                | kernel::lifecycle::DynamicResourceKind::TenantOverlay => TrustTier::D0TypedData,
                kernel::lifecycle::DynamicResourceKind::PolicyBundle
                | kernel::lifecycle::DynamicResourceKind::WorkflowDefinition => {
                    TrustTier::D1ConstrainedPlan
                }
                kernel::lifecycle::DynamicResourceKind::WasmExtension => {
                    TrustTier::D2SandboxedComponent
                }
            };
            if resource.trust_tier < required {
                return Err(DeltaPlanError::InsufficientTrustTier {
                    resource: resource.resource_id.clone(),
                    kind: resource.resource_kind,
                    declared: resource.trust_tier,
                    required,
                });
            }
        }

        let mut ids = std::collections::BTreeSet::new();
        ids.extend(base.resources().keys().cloned());
        ids.extend(candidate.resources().keys().cloned());
        let mut changes = Vec::new();
        for resource_id in ids {
            let before = base.get(&resource_id).cloned();
            let after = candidate.get(&resource_id).cloned();
            if before == after {
                continue;
            }
            let tier = after
                .as_ref()
                .or(before.as_ref())
                .map(|resource| resource.trust_tier);
            changes.push(ResourceChange {
                resource_id,
                before,
                after,
                trust_tier: tier,
            });
        }
        let requires_native_build = changes
            .iter()
            .any(|change| change.trust_tier == Some(TrustTier::D3NativeCompiled));
        Ok(DeltaPlan {
            is_zero_rebuild: !requires_native_build,
            requires_native_build,
            changes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn runtime_paths_are_classified_without_claiming_native_build() {
        assert_eq!(
            SemanticChangeClassifier::classify_path(Path::new("config/tenant.json")),
            SemanticChangeClass::RuntimeData
        );
        assert_eq!(
            SemanticChangeClassifier::classify_path(Path::new("src/lib.rs")),
            SemanticChangeClass::NativeCompiled
        );
        assert!(SemanticChangeClassifier::is_zero_rebuild(
            SemanticChangeClass::RuntimeData
        ));
        assert!(!SemanticChangeClassifier::is_zero_rebuild(
            SemanticChangeClass::NativeCompiled
        ));
    }

    #[test]
    fn root_level_dynamic_directories_are_classified_by_path_components() {
        assert_eq!(
            SemanticChangeClassifier::classify_path(Path::new("policies/access.yaml")),
            SemanticChangeClass::ConstrainedPlan
        );
        assert_eq!(
            SemanticChangeClassifier::classify_path(Path::new("workflows/invoice.json")),
            SemanticChangeClass::ConstrainedPlan
        );
        assert_eq!(
            SemanticChangeClassifier::classify_path(Path::new("routes/public.json")),
            SemanticChangeClass::RuntimeData
        );
    }

    #[test]
    fn native_code_wins_over_dynamic_directory_names() {
        for path in [
            "policies/embedded.rs",
            "workflows/custom.py",
            "config/build.rs",
        ] {
            assert_eq!(
                SemanticChangeClassifier::classify_path(Path::new(path)),
                SemanticChangeClass::NativeCompiled,
                "{path} must never be classified as no-rebuild"
            );
        }
    }

    #[test]
    fn ci_and_compiled_package_workflows_are_not_misclassified_as_runtime_plans() {
        for path in [
            ".github/workflows/deploy.yml",
            ".gitlab/workflows/release.yaml",
            "crates/platform-services/workflows/definitions.yaml",
            "platform/eghil-runtime-control/policies/access.json",
        ] {
            assert_eq!(
                SemanticChangeClassifier::classify_path(Path::new(path)),
                SemanticChangeClass::NativeCompiled,
                "{path} must not be granted a path-only no-rebuild classification"
            );
        }
    }

    #[test]
    fn arbitrary_json_is_not_automatically_runtime_data() {
        // `scripts/` is a build-owned directory (see `build_owned_dirs`), and
        // the comment there explains why: a JSON file under it drives build and
        // release execution, not a runtime-loaded definition. So the path
        // classifies as `NativeCompiled`, not `Unknown`.
        //
        // The property this test exists to protect is the one asserted second:
        // neither classification is zero-rebuild. A JSON file must never be
        // granted a no-rebuild tier just because its extension looks like data.
        assert_eq!(
            SemanticChangeClassifier::classify_path(Path::new("scripts/generate.json")),
            SemanticChangeClass::NativeCompiled,
            "a build-owned script path compiles natively"
        );
        assert!(!SemanticChangeClassifier::is_zero_rebuild(
            SemanticChangeClassifier::classify_path(Path::new("scripts/generate.json"))
        ));
        // Arbitrary JSON outside every known tree is still Unknown, and still
        // not zero-rebuild.
        assert_eq!(
            SemanticChangeClassifier::classify_path(Path::new("assets/data.json")),
            SemanticChangeClass::Unknown
        );
        assert!(!SemanticChangeClassifier::is_zero_rebuild(
            SemanticChangeClassifier::classify_path(Path::new("assets/data.json"))
        ));
    }
}
