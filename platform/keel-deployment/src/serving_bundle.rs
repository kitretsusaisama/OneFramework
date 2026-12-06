//! Assemble a `ServingBundle` from real repository state (KF18 producer).
//!
//! Every hash here is computed from bytes on disk or from a real projection;
//! nothing is copied from a manifest. A missing file is an error rather than a
//! placeholder, for the same reason `artifact_digest` errors: a recorded digest
//! nobody took would verify against nothing.

use std::path::Path;

use keel_foundation::{AppError, AuthorizationRevision, FeatureRevision};
use keel_runtime_data_plane::{
    ConfigRevision, Generation, ModulePins, RouteRevision, RuntimeSnapshot, ServingBundle,
};

/// What the caller already knows about the generation being assembled.
#[derive(Debug, Clone)]
pub struct PlanInputs {
    pub generation: u64,
    pub artifact_path: String,
    pub manifest_path: String,
    pub abi: String,
    pub config_version: u64,
    pub config_hash: String,
    pub feature_revision: u64,
    pub authorization_revision: u64,
}

/// Build a bundle rooted at `root`, refusing escaping paths and missing bytes.
pub fn assemble_serving_bundle(root: &Path, inputs: &PlanInputs) -> Result<ServingBundle, AppError> {
    let artifact = resolve(root, &inputs.artifact_path)?;
    let manifest = resolve(root, &inputs.manifest_path)?;

    let artifact_sha256 = crate::artifact_digest(&artifact)?;
    let manifest_sha256 = crate::artifact_digest(&manifest)?;
    let route_artifact = keel_registry::route_cache_path(root);
    let route_digest = crate::artifact_digest(&route_artifact).map_err(|_| {
        AppError::internal(
            "serving bundle needs a compiled route artifact; run the route compiler first",
        )
    })?;
    let snapshot = RuntimeSnapshot::new(
        Generation::new(inputs.generation),
        RouteRevision {
            manifests_hash: keel_registry::manifests_hash(root)
                .map_err(|e| AppError::internal(format!("manifests hash: {e}")))?,
            artifact_digest: route_digest,
        },
        ConfigRevision {
            version: inputs.config_version,
            hash: inputs.config_hash.clone(),
        },
        FeatureRevision(inputs.feature_revision),
        AuthorizationRevision(inputs.authorization_revision),
        ModulePins::new(
            keel_registry::PackageIndex::module_pins(root)
                .map_err(|e| AppError::internal(format!("module pins: {e}")))?,
        ),
    );
    let bundle = ServingBundle {
        generation: inputs.generation,
        artifact_path: inputs.artifact_path.clone(),
        artifact_sha256,
        manifest_path: inputs.manifest_path.clone(),
        manifest_sha256,
        snapshot,
        abi: inputs.abi.clone(),
        attestation_path: None,
    };
    bundle.validate().map_err(AppError::internal)?;
    Ok(bundle)
}

fn resolve(root: &Path, relative: &str) -> Result<std::path::PathBuf, AppError> {
    keel_registry::resolve_contained(root, relative)
        .map_err(|e| AppError::validation(format!("serving bundle path {relative:?}: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch workspace with one module, one artifact and a compiled route
    /// artifact. The route artifact is REQUIRED: the producer hashes it into
    /// `RouteRevision.artifact_digest`.
    fn fixture(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("kelson-serving-bundle-{name}"));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(root.join("modules/svc")).unwrap();
        std::fs::write(root.join("modules/svc/module.toml"), "name = \"svc\"\nversion = \"0.1.0\"\n").unwrap();
        std::fs::create_dir_all(root.join("artifacts")).unwrap();
        std::fs::write(root.join("artifacts/svc.wasm"), b"\0asm fixture bytes").unwrap();
        std::fs::create_dir_all(root.join("storage/framework")).unwrap();
        std::fs::write(root.join("storage/framework/routes.json"), br#"{"module_abi":1,"manifest_hash":"f","plans":[]}"#).unwrap();
        root
    }

    fn inputs(artifact_path: &str) -> PlanInputs {
        PlanInputs {
            generation: 7,
            artifact_path: artifact_path.into(),
            manifest_path: "modules/svc/module.toml".into(),
            abi: "kelson.handler.v1".into(),
            config_version: 3,
            config_hash: "c".repeat(64),
            feature_revision: 4,
            authorization_revision: 5,
        }
    }

    #[test]
    fn the_producer_digests_the_real_bytes_and_binds_the_generation() {
        let root = fixture("happy");
        let bundle = assemble_serving_bundle(&root, &inputs("artifacts/svc.wasm"))
            .expect("bundle assembles from real bytes");
        assert_eq!(bundle.generation, 7);
        assert_eq!(
            bundle.artifact_sha256,
            crate::artifact_digest(&root.join("artifacts/svc.wasm")).unwrap()
        );
        assert_eq!(bundle.snapshot.generation.value(), 7);
        bundle.validate().expect("assembled bundle validates");
    }

    #[test]
    fn a_missing_artifact_is_an_error_not_a_placeholder_digest() {
        let root = fixture("missing");
        let result = assemble_serving_bundle(&root, &inputs("artifacts/absent.wasm"));
        assert!(result.is_err(), "an unhashable artifact must not yield a bundle");
    }

    #[test]
    fn an_escaping_artifact_path_is_refused() {
        let root = fixture("escape");
        let result = assemble_serving_bundle(&root, &inputs("../../etc/passwd"));
        assert!(result.is_err(), "a path outside the root must be refused");
    }
}
