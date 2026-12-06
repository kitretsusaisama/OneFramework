//! A serving bundle: the one artifact the KF18 reconciler fetches for an exact
//! generation. See `docs/superpowers/specs/2026-12-07-serving-bundle-format.md`.
//!
//! The type is deliberately value-only: paths plus digests, plus the
//! `RuntimeSnapshot` it publishes. It computes no hash over itself (a bundle
//! carrying its own digest could be edited into a contradiction, exactly as
//! ADR 0027 argues for the plan hash) and it does not enforce containment
//! against a filesystem — that needs a root, which belongs to the producer.

use serde::{Deserialize, Serialize};

use crate::snapshot::RuntimeSnapshot;

/// Content-addressed reference to one KF17 generation's serving inputs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServingBundle {
    /// The generation this bundle serves. Must equal `snapshot.generation.value()`.
    pub generation: u64,
    /// Root-relative path to the executable bytes (`.wasm`).
    pub artifact_path: String,
    /// SHA-256 of those bytes, recomputed by the consumer from the file.
    pub artifact_sha256: String,
    /// Root-relative path to the reviewed sidecar `ModuleManifest`.
    pub manifest_path: String,
    /// SHA-256 of that sidecar.
    pub manifest_sha256: String,
    /// Exactly the snapshot the plane publishes for this generation.
    pub snapshot: RuntimeSnapshot,
    /// The host ABI these bytes target. A bundle is not portable across ABIs.
    pub abi: String,
    /// Optional root-relative detached attestation over the bundle.
    pub attestation_path: Option<String>,
}

impl ServingBundle {
    /// Structural checks that need no filesystem. Byte digests are NOT checked
    /// here: only the consumer, reading the real files, can prove them.
    pub fn validate(&self) -> Result<(), String> {
        if self.snapshot.generation.value() != self.generation {
            return Err(format!(
                "bundle generation {} does not match its snapshot generation {}",
                self.generation,
                self.snapshot.generation.value()
            ));
        }
        self.snapshot
            .validate()
            .map_err(|error| format!("bundle snapshot is invalid: {error}"))?;
        if self.abi.is_empty() || self.abi.len() > 128 {
            return Err("bundle ABI tag must be 1..128 bytes".into());
        }
        for (name, path) in [
            ("artifact_path", Some(&self.artifact_path)),
            ("manifest_path", Some(&self.manifest_path)),
            ("attestation_path", self.attestation_path.as_ref()),
        ] {
            if let Some(path) = path {
                if path.is_empty() {
                    return Err(format!("bundle {name} must not be empty"));
                }
                if path.starts_with('/')
                    || path.contains('\\')
                    || path.split('/').any(|segment| segment == "..")
                {
                    return Err(format!(
                        "bundle {name} {path:?} must be a root-relative forward-slash path with no '..'"
                    ));
                }
            }
        }
        for (name, value) in [
            ("artifact_sha256", &self.artifact_sha256),
            ("manifest_sha256", &self.manifest_sha256),
        ] {
            if value.len() != 64
                || !value
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(format!("bundle {name} must be 64 lowercase hex characters"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::{ConfigRevision, Generation, ModulePins, RouteRevision};
    use keel_foundation::{AuthorizationRevision, FeatureRevision};

    fn snapshot(generation: u64) -> RuntimeSnapshot {
        RuntimeSnapshot::new(
            Generation::new(generation),
            RouteRevision {
                manifests_hash: "a".repeat(64),
                artifact_digest: "b".repeat(64),
            },
            ConfigRevision { version: 1, hash: "c".repeat(64) },
            FeatureRevision(1),
            AuthorizationRevision(1),
            ModulePins::default(),
        )
    }

    fn digest(byte: char) -> String { byte.to_string().repeat(64) }

    #[test]
    fn snapshot_generation_must_match_the_bundle_generation() {
        let bundle = ServingBundle {
            generation: 2,
            artifact_path: "modules/svc.wasm".into(),
            artifact_sha256: digest('d'),
            manifest_path: "modules/module.toml".into(),
            manifest_sha256: digest('e'),
            snapshot: snapshot(1),
            abi: "kelson.handler.v1".into(),
            attestation_path: None,
        };
        assert!(bundle.validate().is_err(), "generation 1 snapshot cannot serve generation 2");
    }

    #[test]
    fn a_contained_and_consistent_bundle_validates() {
        let bundle = ServingBundle {
            generation: 2,
            artifact_path: "modules/svc.wasm".into(),
            artifact_sha256: digest('d'),
            manifest_path: "modules/module.toml".into(),
            manifest_sha256: digest('e'),
            snapshot: snapshot(2),
            abi: "kelson.handler.v1".into(),
            attestation_path: None,
        };
        bundle.validate().expect("bundle is internally consistent");
    }

    #[test]
    fn absolute_or_escaping_paths_are_refused() {
        let mut bundle = ServingBundle {
            generation: 1,
            artifact_path: "../escape.wasm".into(),
            artifact_sha256: digest('d'),
            manifest_path: "modules/module.toml".into(),
            manifest_sha256: digest('e'),
            snapshot: snapshot(1),
            abi: "kelson.handler.v1".into(),
            attestation_path: None,
        };
        assert!(bundle.validate().is_err(), "escaping path refused");
        bundle.artifact_path = "modules/svc.wasm".into();
        bundle.validate().expect("in-root path accepted");
    }
}
