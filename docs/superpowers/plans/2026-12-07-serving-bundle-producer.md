# Serving Bundle Type + Producer — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans. Steps use checkbox (`- [ ]`).

**Goal:** Add the `ServingBundle` type (design in `2026-12-07-serving-bundle-format.md`) and a
producer that assembles one from real repository state, so a KF18 artifact port later has
something concrete to fetch. No verifier in this slice — the port comes after the producer.

**Architecture:** Two placements, each respecting the dependency matrix (verified):
- the **type** in `platform/keel-runtime-data-plane` (class `foundation`), because it must
  embed `RuntimeSnapshot` and a `generation: u64` + digests, and **neither
  `keel-deployment` (enterprise) nor `keel-runtime-control` (application) may be relied on**:
  enterprise may not depend on `application`, and application may not depend on `enterprise`.
  Putting the type in the foundation crate lets both read it with no new class edge.
- the **producer** in `platform/keel-deployment` (class `enterprise`), which can reach
  `keel-registry` (application), `keel-configuration` (application), `keel-runtime-data-plane`
  (foundation) and `keel-contracts` (foundation).

**Why the type cannot be in `keel-runtime-control`:** its class is `application`
(`deps-policy.toml:487`), and `Class::Application.allowed_deps()` is
`[Foundation, Security, Execution, Application, Module]` (`automation/keel-analyzer/src/lib.rs:296`).
`keel-deployment` is `enterprise`; an application crate may not depend on it.

**Tech Stack:** serde, `sha2` (both already on the foundation crate), `RuntimeSnapshot`,
`keel_registry::{manifests_hash, module_pins, RouteCacheArtifact}`, `ConfigSnapshot`.

---

## File Structure

- **Create** `platform/keel-runtime-data-plane/src/bundle.rs` — `ServingBundle` + validation.
- **Modify** `platform/keel-runtime-data-plane/src/lib.rs` — `pub mod bundle;` + re-export.
- **Create** `platform/keel-deployment/src/serving_bundle.rs` — `assemble_serving_bundle`.
- **Modify** `platform/keel-deployment/src/lib.rs` — `pub mod serving_bundle;` + re-export.
- **Modify** `deps-policy.toml` — add `keel-registry`, `keel-configuration`,
  `keel-runtime-data-plane`, `keel-contracts` to `[allow."keel-deployment"].platform` (only
  edges actually used; run `xtask dep-rules` to confirm the exact set).
- **Modify** `platform/keel-deployment/Cargo.toml` — the same workspace deps.

---

### Task 1: The `ServingBundle` type

**Files:** create `platform/keel-runtime-data-plane/src/bundle.rs`; modify `lib.rs`.

- [ ] **Step 1: Write the failing test** — in `bundle.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(generation: u64) -> RuntimeSnapshot {
        RuntimeSnapshot::new(
            Generation::new(generation),
            super::super::snapshot::RouteRevision {
                manifests_hash: "a".repeat(64),
                artifact_digest: "b".repeat(64),
            },
            super::super::snapshot::ConfigRevision { version: 1, hash: "c".repeat(64) },
            keel_foundation::FeatureRevision(1),
            keel_foundation::AuthorizationRevision(1),
            super::super::snapshot::ModulePins::default(),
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
            snapshot: snapshot(1), // wrong on purpose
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
```

- [ ] **Step 2: Run — expect FAIL** (`no module bundle`).
`cargo test -p keel-runtime-data-plane --offline bundle` (timeout 600000)

- [ ] **Step 3: Implement** — create `bundle.rs`:

```rust
//! A serving bundle: the one artifact the KF18 reconciler fetches for an exact
//! generation. See `docs/superpowers/specs/2026-12-07-serving-bundle-format.md`.
//!
//! The type is deliberately value-only: paths plus digests, plus the
//! `RuntimeSnapshot` it publishes. It computes no hash over itself (a bundle
//! carrying its own digest could be edited into a contradiction, exactly as
//! ADR 0027 argues for the plan hash) and it does not enforce containment —
//! that needs a filesystem root, which belongs to the producer, not the value.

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
                if path.starts_with('/') || path.contains('\\') || path.split('/').any(|s| s == "..") {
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
                || !value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(format!("bundle {name} must be 64 lowercase hex characters"));
            }
        }
        Ok(())
    }
}
```

Add to `platform/keel-runtime-data-plane/src/lib.rs`: `pub mod bundle;` and
`pub use bundle::ServingBundle;`.

- [ ] **Step 4: Run — expect PASS** (3 tests).
- [ ] **Step 5: Commit**
```
git add platform/keel-runtime-data-plane/src/bundle.rs platform/keel-runtime-data-plane/src/lib.rs
git commit -m "feat(distribution): ServingBundle value type for KF18 generations"
```

---

### Task 2: The producer in `keel-deployment`

**Files:** create `platform/keel-deployment/src/serving_bundle.rs`; modify its `lib.rs`,
`Cargo.toml`, and `deps-policy.toml`.

- [ ] **Step 1: Write the failing test** — builds a real workspace fixture tree:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch workspace with one module, one artifact and a compiled route
    /// artifact, removed before use. The route artifact is REQUIRED: the
    /// producer hashes it into `RouteRevision.artifact_digest`.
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

    #[test]
    fn the_producer_digests_the_real_bytes_and_binds_the_generation() {
        let root = fixture("happy");
        let bundle = assemble_serving_bundle(&root, &super::PlanInputs {
            generation: 7,
            artifact_path: "artifacts/svc.wasm".into(),
            manifest_path: "modules/svc/module.toml".into(),
            abi: "kelson.handler.v1".into(),
            config_version: 3,
            config_hash: "c".repeat(64),
            feature_revision: 4,
            authorization_revision: 5,
        })
        .expect("bundle assembles from real bytes");
        assert_eq!(bundle.generation, 7);
        assert_eq!(bundle.artifact_sha256, crate::artifact_digest(&root.join("artifacts/svc.wasm")).unwrap());
        assert_eq!(bundle.snapshot.generation.value(), 7);
        bundle.validate().expect("assembled bundle validates");
    }

    #[test]
    fn a_missing_artifact_is_an_error_not_a_placeholder_digest() {
        let root = fixture("missing");
        let result = assemble_serving_bundle(&root, &super::PlanInputs {
            generation: 1,
            artifact_path: "artifacts/absent.wasm".into(),
            manifest_path: "modules/svc/module.toml".into(),
            abi: "kelson.handler.v1".into(),
            config_version: 1,
            config_hash: "c".repeat(64),
            feature_revision: 1,
            authorization_revision: 1,
        });
        assert!(result.is_err(), "an unhashable artifact must not yield a bundle");
    }

    #[test]
    fn an_escaping_artifact_path_is_refused() {
        let root = fixture("escape");
        let result = assemble_serving_bundle(&root, &super::PlanInputs {
            generation: 1,
            artifact_path: "../../etc/passwd".into(),
            manifest_path: "modules/svc/module.toml".into(),
            abi: "kelson.handler.v1".into(),
            config_version: 1,
            config_hash: "c".repeat(64),
            feature_revision: 1,
            authorization_revision: 1,
        });
        assert!(result.is_err(), "a path outside the root must be refused");
    }
}
```

- [ ] **Step 2: Run — expect FAIL.**
- [ ] **Step 3: Implement** — `serving_bundle.rs`:

```rust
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
        ConfigRevision { version: inputs.config_version, hash: inputs.config_hash.clone() },
        FeatureRevision(inputs.feature_revision),
        AuthorizationRevision(inputs.authorization_revision),
        ModulePins::new(keel_registry::module_pins(root)
            .map_err(|e| AppError::internal(format!("module pins: {e}")))?),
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
```

- [ ] **Step 4:** Add the workspace deps to `platform/keel-deployment/Cargo.toml`
  (`keel-registry`, `keel-runtime-data-plane`, and whichever of `keel-configuration` /
  `keel-contracts` are actually used — do not add unused ones) and the same names to
  `[allow."keel-deployment"].platform` in `deps-policy.toml`.

- [ ] **Step 5:** Run `cargo test -p keel-deployment --offline serving_bundle` and
  `"$HOME/.cache/kelson/xtask-build/debug/xtask" dep-rules`. If dep-rules reports a class
  edge, the placement is wrong — report it rather than widening the policy.
- [ ] **Step 6: Commit**

---

### Task 3: Verify + update the design note

- [ ] `cargo test -p keel-runtime-data-plane --offline` → all pass.
- [ ] `cargo test -p keel-deployment --offline` → all pass.
- [ ] `cargo test -p keel-runtime-control --features serving-bridge,fleet-trust-enforcement --offline` → still green (no regression).
- [ ] `xtask dep-rules` → clean; `python scripts/consumer_audit.py` → 0.
- [ ] In `2026-12-07-serving-bundle-format.md`, change Status to
  `PARTIAL: type + producer implemented; consumer port pending`.
- [ ] Commit.

---

## Self-Review

- **Spec coverage:** implements §2 (the format) and §4 (placement) of the design note. Explicitly does **not** implement §5's port — the note says the producer lands first, and this plan obeys it.
- **Placement risk:** the biggest risk is the dependency matrix. The plan states the rule and says to report rather than widen policy. If `enterprise → registry` is disallowed, the fallback is to put the producer beside the route compiler in `keel-registry`; that is a decision for the maintainer, not something to force.
- **No placeholders:** every function body is shown; Task 2 Step 4 deliberately names only the deps that end up used, because adding unused ones fails the same gate.
- **Honesty:** no verifier, no claim that a bundle is safe to serve. `validate()` explicitly says byte digests are the consumer's job.
