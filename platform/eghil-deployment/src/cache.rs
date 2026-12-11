//! Build-cache manifests (D23).
//!
//! One record per successful build, content-addressed by every input the
//! caller can observe: framework version, profile, package set, canonical
//! feature list, toolchain string and a digest of the source tree. Artifacts
//! are recorded with their own SHA-256 so a cache hit is a claim that can be
//! re-checked, never a filename that happens to exist.
//!
//! Honest limits, stated where they are enforced: this is not cargo's own
//! fingerprint. A different rustc build sharing a version string, or an
//! environment input that changes codegen (`RUSTFLAGS`, a different target),
//! is invisible here — the caller folds those into the key it passes. What
//! the record does guarantee is that `kelson build --use-cache` skips Cargo
//! only when the source tree, toolchain, profile, package set, feature set
//! *and* the bytes of every recorded artifact are identical to the build that
//! produced them.

use std::path::{Path, PathBuf};

use eghil_foundation::AppError;
use serde::{Deserialize, Serialize};

use crate::{sha256_hex, BuildProfile};

pub const CACHE_SCHEMA: u32 = 1;

/// Workspace-relative directory holding one record per build key.
pub const CACHE_DIR: &str = "storage/framework/cache";

/// The inputs a cache key is made of. `target` is the package set exactly as
/// the build names it (sorted, comma-joined), so `-p a -p b` and `-p a` can
/// never share a record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheInput {
    pub version: String,
    pub profile: BuildProfile,
    pub target: String,
    /// Where the artifacts were written (empty = the workspace `target/`
    /// directory). Two builds with the same packages but different target
    /// directories must not share a record: their artifacts are elsewhere.
    #[serde(default)]
    pub output_dir: String,
    #[serde(default)]
    pub features: Vec<String>,
    pub toolchain: String,
    pub source_digest: String,
}

/// One artifact the build produced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedArtifact {
    pub name: String,
    /// Workspace-relative slash path; an absolute path is kept as written so
    /// a custom target directory outside the workspace still verifies.
    pub path: String,
    pub sha256: String,
}

/// The durable record. `key` is derived from `input`; it is stored so a
/// hand-edited input is detected rather than trusted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheManifest {
    pub schema: u32,
    pub key: String,
    #[serde(flatten)]
    pub input: CacheInput,
    pub artifacts: Vec<CachedArtifact>,
    pub built_unix: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheVerdict {
    Hit,
    Miss(String),
}

impl CacheVerdict {
    pub fn is_hit(&self) -> bool {
        matches!(self, CacheVerdict::Hit)
    }

    pub fn reason(&self) -> Option<&str> {
        match self {
            CacheVerdict::Hit => None,
            CacheVerdict::Miss(reason) => Some(reason),
        }
    }
}

/// Trim, drop empties, dedupe and sort: the one canonical spelling of a
/// feature set, so ordering in a manifest never changes a key.
pub fn canonical_features(raw: &[String]) -> Vec<String> {
    let mut out: Vec<String> = raw
        .iter()
        .map(|feature| feature.trim().to_string())
        .filter(|feature| !feature.is_empty())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The content key for one build request. Feature order and duplicates are
/// canonicalised first; everything else is compared verbatim.
pub fn cache_key(input: &CacheInput) -> String {
    let materials = format!(
        "schema={CACHE_SCHEMA}\nversion={}\nprofile={}\ntarget={}\noutput={}\nfeatures={}\ntoolchain={}\nsource={}\n",
        input.version,
        input.profile.as_str(),
        input.target,
        input.output_dir,
        canonical_features(&input.features).join(","),
        input.toolchain,
        input.source_digest,
    );
    sha256_hex(materials.as_bytes())
}

pub fn cache_dir(root: &Path) -> PathBuf {
    root.join(CACHE_DIR)
}

pub fn cache_path(root: &Path, key: &str) -> PathBuf {
    cache_dir(root).join(format!("{key}.json"))
}

pub fn write_cache(root: &Path, manifest: &CacheManifest) -> Result<PathBuf, AppError> {
    let path = cache_path(root, &manifest.key);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            AppError::internal(format!(
                "cache {}: cannot create: {error}",
                parent.display()
            ))
        })?;
    }
    let raw = serde_json::to_string_pretty(manifest)
        .map_err(|error| AppError::internal(format!("cache serialize: {error}")))?;
    std::fs::write(&path, raw).map_err(|error| {
        AppError::internal(format!("cache {}: cannot write: {error}", path.display()))
    })?;
    Ok(path)
}

/// Read one record. Absence is `Ok(None)`; an unreadable or malformed record
/// is an error, because "there is a file that does not parse" is different
/// from "this build was never recorded" — the caller reports the reason and
/// rebuilds, never silently treats corruption as a hit.
pub fn read_cache(root: &Path, key: &str) -> Result<Option<CacheManifest>, AppError> {
    let path = cache_path(root, key);
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(AppError::internal(format!(
                "cache {}: cannot read: {error}",
                path.display()
            )))
        }
    };
    serde_json::from_str(&raw).map(Some).map_err(|error| {
        AppError::validation(format!("cache {}: does not parse: {error}", path.display()))
    })
}

/// Identity check: same schema, unmodified key, and every input equal.
pub fn validate_cache(manifest: &CacheManifest, expected: &CacheInput) -> CacheVerdict {
    if manifest.schema != CACHE_SCHEMA {
        return CacheVerdict::Miss(format!(
            "record schema {} is not {CACHE_SCHEMA}",
            manifest.schema
        ));
    }
    let derived = cache_key(&manifest.input);
    if derived != manifest.key {
        return CacheVerdict::Miss(
            "record input no longer hashes to its recorded key (edited or corrupt)".into(),
        );
    }
    if manifest.input.version != expected.version {
        return CacheVerdict::Miss(format!(
            "framework version {} != {}",
            manifest.input.version, expected.version
        ));
    }
    if manifest.input.profile != expected.profile {
        return CacheVerdict::Miss(format!(
            "profile {} != {}",
            manifest.input.profile.as_str(),
            expected.profile.as_str()
        ));
    }
    if manifest.input.target != expected.target {
        return CacheVerdict::Miss(format!(
            "target set {} != {}",
            manifest.input.target, expected.target
        ));
    }
    if manifest.input.output_dir != expected.output_dir {
        return CacheVerdict::Miss(format!(
            "output directory {:?} != {:?}",
            manifest.input.output_dir, expected.output_dir
        ));
    }
    if canonical_features(&manifest.input.features) != canonical_features(&expected.features) {
        return CacheVerdict::Miss(format!(
            "feature set [{}] != [{}]",
            canonical_features(&manifest.input.features).join(","),
            canonical_features(&expected.features).join(",")
        ));
    }
    if manifest.input.toolchain != expected.toolchain {
        return CacheVerdict::Miss(format!(
            "toolchain {:?} != {:?}",
            manifest.input.toolchain, expected.toolchain
        ));
    }
    if manifest.input.source_digest != expected.source_digest {
        return CacheVerdict::Miss("source tree changed since the recorded build".into());
    }
    CacheVerdict::Hit
}

/// Re-hash every recorded artifact. Read-only: nothing is written and no
/// binary is run.
pub fn verify_artifacts(root: &Path, manifest: &CacheManifest) -> CacheVerdict {
    if manifest.artifacts.is_empty() {
        return CacheVerdict::Miss(
            "record names no artifacts (identity-only record, never a build hit)".into(),
        );
    }
    for artifact in &manifest.artifacts {
        let path = Path::new(&artifact.path);
        let resolved = if path.is_absolute() {
            path.to_path_buf()
        } else {
            root.join(path)
        };
        let bytes = match std::fs::read(&resolved) {
            Ok(bytes) => bytes,
            Err(error) => {
                return CacheVerdict::Miss(format!(
                    "artifact {} missing at {}: {error}",
                    artifact.name,
                    resolved.display()
                ))
            }
        };
        let actual = sha256_hex(&bytes);
        if actual != artifact.sha256 {
            return CacheVerdict::Miss(format!(
                "artifact {} hash mismatch (recorded {}, on disk {})",
                artifact.name, artifact.sha256, actual
            ));
        }
    }
    CacheVerdict::Hit
}

/// Store a built artifact path workspace-relatively when it lives inside the
/// root; absolute otherwise. Slash form keeps records portable between
/// Windows and Unix checkouts of the same source.
pub fn artifact_path_text(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .map(|relative| relative.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| path.to_string_lossy().replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kelson-cache-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn input(tag: &str) -> CacheInput {
        CacheInput {
            version: "0.1.0".into(),
            profile: BuildProfile::Release,
            target: "kelson-demo,kelson-worker".into(),
            output_dir: String::new(),
            features: vec!["storage-tenant-ports".into(), "caching-tenant-ports".into()],
            toolchain: format!("rustc 1.90.0 ({tag})"),
            source_digest: format!("source-{tag}"),
        }
    }

    fn manifest(tag: &str, artifacts: Vec<CachedArtifact>) -> CacheManifest {
        let input = input(tag);
        CacheManifest {
            schema: CACHE_SCHEMA,
            key: cache_key(&input),
            input,
            artifacts,
            built_unix: 1_700_000_000,
            duration_ms: 1234,
        }
    }

    #[test]
    fn features_are_canonicalised() {
        let features = canonical_features(&[
            " tcp ".into(),
            "a".into(),
            "a".into(),
            "".into(),
            "B".into(),
        ]);
        assert_eq!(
            features,
            vec!["B".to_string(), "a".to_string(), "tcp".to_string()]
        );
    }

    #[test]
    fn the_key_moves_with_every_input_and_only_there() {
        let base = input("one");
        let key = cache_key(&base);

        let mut reordered = base.clone();
        reordered.features = vec!["storage-tenant-ports".into(), "caching-tenant-ports".into()];
        assert_eq!(cache_key(&reordered), key, "feature order is not identity");

        for mutate in [
            (|i: &mut CacheInput| i.toolchain = "rustc 1.91.0".into()) as fn(&mut CacheInput),
            |i: &mut CacheInput| i.source_digest = "other".into(),
            |i: &mut CacheInput| i.target = "kelson-demo".into(),
            |i: &mut CacheInput| i.output_dir = "cache/target".into(),
            |i: &mut CacheInput| i.profile = BuildProfile::Dev,
            |i: &mut CacheInput| i.version = "0.2.0".into(),
            |i: &mut CacheInput| i.features.push("realtime".into()),
        ] {
            let mut changed = base.clone();
            mutate(&mut changed);
            assert_ne!(cache_key(&changed), key, "every input is part of the key");
        }
    }

    #[test]
    fn a_record_round_trips_under_the_content_key() {
        let root = fixture_root("round-trip");
        let record = manifest("one", Vec::new());
        let path = write_cache(&root, &record).unwrap();
        assert_eq!(path, cache_path(&root, &record.key));
        assert!(path
            .ends_with(Path::new("storage/framework/cache").join(format!("{}.json", record.key))));

        let loaded = read_cache(&root, &record.key).unwrap().unwrap();
        assert_eq!(loaded, record);
        assert!(read_cache(&root, "absent").unwrap().is_none());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_tampered_input_no_longer_matches_its_key() {
        let expected = input("one");
        let mut record = manifest("one", Vec::new());
        assert_eq!(validate_cache(&record, &expected), CacheVerdict::Hit);
        record.input.source_digest = "rewritten".into();
        let verdict = validate_cache(&record, &expected);
        assert!(!verdict.is_hit());
        assert!(verdict.reason().unwrap().contains("no longer hashes"));
    }

    #[test]
    fn every_input_mismatch_names_its_reason() {
        let base = input("one");
        let record = manifest("one", Vec::new());

        let mut version = base.clone();
        version.version = "9.9.9".into();
        let mut profile = base.clone();
        profile.profile = BuildProfile::Dev;
        let mut target = base.clone();
        target.target = "kelson-demo".into();
        let mut output = base.clone();
        output.output_dir = "elsewhere/target".into();
        let mut features = base.clone();
        features.features = vec!["realtime".into()];
        let mut toolchain = base.clone();
        toolchain.toolchain = "rustc 1.99.0".into();
        let mut source = base.clone();
        source.source_digest = "different".into();

        let cases: Vec<(CacheInput, &str)> = vec![
            (version, "framework version"),
            (profile, "profile"),
            (target, "target set"),
            (output, "output directory"),
            (features, "feature set"),
            (toolchain, "toolchain"),
            (source, "source tree changed"),
        ];
        for (expected, needle) in cases {
            let verdict = validate_cache(&record, &expected);
            assert!(!verdict.is_hit(), "{needle}: {verdict:?}");
            assert!(
                verdict.reason().unwrap().contains(needle),
                "{needle}: {verdict:?}"
            );
        }
    }

    #[test]
    fn artifact_bytes_are_rechecked_not_trusted() {
        let root = fixture_root("artifacts");
        let binary = root.join("target/release/kelson-demo");
        std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
        std::fs::write(&binary, b"v1").unwrap();
        let artifact = CachedArtifact {
            name: "kelson-demo".into(),
            path: artifact_path_text(&root, &binary),
            sha256: sha256_hex(b"v1"),
        };
        assert_eq!(artifact.path, "target/release/kelson-demo");
        let record = manifest("one", vec![artifact.clone()]);
        assert_eq!(verify_artifacts(&root, &record), CacheVerdict::Hit);

        std::fs::write(&binary, b"v2").unwrap();
        let verdict = verify_artifacts(&root, &record);
        assert!(verdict.reason().unwrap().contains("hash mismatch"));

        std::fs::remove_file(&binary).unwrap();
        let verdict = verify_artifacts(&root, &record);
        assert!(verdict.reason().unwrap().contains("missing"));

        let identity_only = manifest("one", Vec::new());
        let verdict = verify_artifacts(&root, &identity_only);
        assert!(
            verdict.reason().unwrap().contains("no artifacts"),
            "an identity record can never be a build hit"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_malformed_record_is_an_error_not_an_absence() {
        let root = fixture_root("malformed");
        std::fs::create_dir_all(cache_dir(&root)).unwrap();
        std::fs::write(cache_path(&root, "deadbeef"), "{not json").unwrap();
        assert!(read_cache(&root, "deadbeef").is_err());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn an_absolute_artifact_path_survives_the_record() {
        let root = fixture_root("absolute");
        let outside = fixture_root("outside");
        std::fs::write(outside.join("kelson"), b"bytes").unwrap();
        let path = outside.join("kelson");
        assert_eq!(
            artifact_path_text(&root, &path),
            path.to_string_lossy().replace('\\', "/")
        );
        let artifact = CachedArtifact {
            name: "kelson".into(),
            path: artifact_path_text(&root, &path),
            sha256: sha256_hex(b"bytes"),
        };
        let record = manifest("absolute", vec![artifact]);
        assert_eq!(verify_artifacts(&root, &record), CacheVerdict::Hit);
        std::fs::remove_dir_all(&root).ok();
        std::fs::remove_dir_all(&outside).ok();
    }
}
