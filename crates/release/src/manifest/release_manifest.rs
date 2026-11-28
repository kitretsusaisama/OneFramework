use super::artifact_descriptor::ArtifactDescriptor;
use super::signature_set::SignatureSet;
use kernel::version::SemanticVersion;
use serde::{Deserialize, Serialize};

pub const RELEASE_MANIFEST_SCHEMA_V1: u32 = 1;
pub const RELEASE_MANIFEST_SCHEMA_V2: u32 = 2;
pub const RELEASE_MANIFEST_SCHEMA_V3: u32 = 3;
pub const RELEASE_SIGNATURE_CONTEXT: &[u8] = b"KELSON-RELEASE-MANIFEST\0";

/// A digest-addressed piece of release evidence. Paths are relative to the
/// immutable release root and are validated before serialization/signing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceReference {
    pub relative_path: String,
    pub sha256_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyDescriptor {
    pub name: String,
    pub version: String,
    pub sha256_hex: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationCompatibility {
    pub schema_family: String,
    pub minimum_reader_version: String,
    pub maximum_writer_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_migration: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseManifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub application_name: String,
    pub version: SemanticVersion,
    pub created_at_utc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_triple: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub architecture: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<DependencyDescriptor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration_compatibility: Option<MigrationCompatibility>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_runtime_generation: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sbom: Option<EvidenceReference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<EvidenceReference>,
    pub artifacts: Vec<ArtifactDescriptor>,
    pub signatures: SignatureSet,
}

fn default_schema_version() -> u32 {
    RELEASE_MANIFEST_SCHEMA_V1
}

impl ReleaseManifest {
    pub fn new(
        application_name: impl Into<String>,
        version: SemanticVersion,
        created_at_utc: impl Into<String>,
    ) -> Self {
        Self {
            schema_version: RELEASE_MANIFEST_SCHEMA_V1,
            application_name: application_name.into(),
            version,
            created_at_utc: created_at_utc.into(),
            target_triple: None,
            architecture: None,
            dependencies: Vec::new(),
            migration_compatibility: None,
            required_runtime_generation: None,
            sbom: None,
            provenance: None,
            artifacts: Vec::new(),
            signatures: SignatureSet::new(),
        }
    }

    /// Opt into the KF15 schema. V2 is deliberately stricter than the legacy
    /// representation and requires complete compatibility/runtime evidence.
    pub fn use_schema_v2(
        &mut self,
        target_triple: impl Into<String>,
        architecture: impl Into<String>,
        migration_compatibility: MigrationCompatibility,
        required_runtime_generation: u64,
    ) {
        self.schema_version = RELEASE_MANIFEST_SCHEMA_V2;
        self.target_triple = Some(target_triple.into());
        self.architecture = Some(architecture.into());
        self.migration_compatibility = Some(migration_compatibility);
        self.required_runtime_generation = Some(required_runtime_generation);
    }

    pub fn add_artifact(&mut self, artifact: ArtifactDescriptor) {
        self.artifacts.push(artifact);
    }

    /// Opt into encrypted-artifact schema v3. Existing v1/v2 manifests remain
    /// valid and byte-compatible because absent optional descriptors are
    /// omitted from the signed serialization.
    pub fn use_schema_v3(
        &mut self,
        target_triple: impl Into<String>,
        architecture: impl Into<String>,
        migration_compatibility: MigrationCompatibility,
        required_runtime_generation: u64,
    ) {
        self.use_schema_v2(
            target_triple,
            architecture,
            migration_compatibility,
            required_runtime_generation,
        );
        self.schema_version = RELEASE_MANIFEST_SCHEMA_V3;
    }

    /// Canonical signing payload. Signatures are intentionally excluded to
    /// avoid a recursive digest; all release metadata and artifact identities
    /// remain inside the signed envelope.
    pub fn signing_bytes(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        #[derive(Serialize)]
        struct Unsigned<'a> {
            schema_version: u32,
            application_name: &'a str,
            version: SemanticVersion,
            created_at_utc: &'a str,
            target_triple: &'a Option<String>,
            architecture: &'a Option<String>,
            dependencies: &'a [DependencyDescriptor],
            migration_compatibility: &'a Option<MigrationCompatibility>,
            required_runtime_generation: &'a Option<u64>,
            sbom: &'a Option<EvidenceReference>,
            provenance: &'a Option<EvidenceReference>,
            artifacts: &'a [ArtifactDescriptor],
        }
        let payload = Unsigned {
            schema_version: self.schema_version,
            application_name: &self.application_name,
            version: self.version,
            created_at_utc: &self.created_at_utc,
            target_triple: &self.target_triple,
            architecture: &self.architecture,
            dependencies: &self.dependencies,
            migration_compatibility: &self.migration_compatibility,
            required_runtime_generation: &self.required_runtime_generation,
            sbom: &self.sbom,
            provenance: &self.provenance,
            artifacts: &self.artifacts,
        };
        let mut bytes = RELEASE_SIGNATURE_CONTEXT.to_vec();
        bytes.extend(
            serde_json::to_vec(&payload).map_err(|e| format!("serialize release payload: {e}"))?,
        );
        Ok(bytes)
    }

    /// Structural validation is performed before signing and before any
    /// artifact can be accepted by a verifier.
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(
            self.schema_version,
            RELEASE_MANIFEST_SCHEMA_V1 | RELEASE_MANIFEST_SCHEMA_V2 | RELEASE_MANIFEST_SCHEMA_V3
        ) {
            return Err(format!(
                "unsupported release manifest schema {}",
                self.schema_version
            ));
        }
        if self.application_name.trim().is_empty() {
            return Err("application_name must not be empty".into());
        }
        time::OffsetDateTime::parse(
            &self.created_at_utc,
            &time::format_description::well_known::Rfc3339,
        )
        .map_err(|e| format!("created_at_utc must be RFC3339: {e}"))?;
        if self.artifacts.is_empty() {
            return Err("release manifest must contain at least one artifact".into());
        }
        if self.schema_version >= RELEASE_MANIFEST_SCHEMA_V2 {
            if self.target_triple.as_deref().is_none_or(str::is_empty)
                || self.architecture.as_deref().is_none_or(str::is_empty)
                || self.migration_compatibility.is_none()
                || self.required_runtime_generation.unwrap_or(0) == 0
                || self.sbom.is_none()
                || self.provenance.is_none()
            {
                return Err("schema v2 requires target, architecture, migration compatibility, runtime generation, SBOM and provenance references".into());
            }
            for artifact in &self.artifacts {
                if artifact.target_triple.as_deref().is_none_or(str::is_empty)
                    || artifact.architecture.as_deref().is_none_or(str::is_empty)
                {
                    return Err(format!(
                        "schema v2 artifact {:?} is missing target triple or architecture",
                        artifact.name
                    ));
                }
            }
        }
        let mut names = std::collections::BTreeSet::new();
        let mut paths = std::collections::BTreeSet::new();
        for artifact in &self.artifacts {
            if artifact.name.trim().is_empty() || !names.insert(artifact.name.as_str()) {
                return Err(format!(
                    "artifact name is empty or duplicated: {:?}",
                    artifact.name
                ));
            }
            validate_relative_path(&artifact.relative_path)?;
            if !paths.insert(artifact.relative_path.as_str()) {
                return Err(format!(
                    "artifact path is duplicated: {:?}",
                    artifact.relative_path
                ));
            }
            validate_sha256(&artifact.sha256_hex, "artifact digest")?;
            if artifact.size_bytes == 0 {
                return Err(format!("artifact {:?} has zero size", artifact.name));
            }
            if artifact.media_type.trim().is_empty() {
                return Err(format!("artifact {:?} has no media type", artifact.name));
            }
            if self.schema_version == RELEASE_MANIFEST_SCHEMA_V3 {
                let is_wasm = artifact.media_type.eq_ignore_ascii_case("application/wasm")
                    || artifact
                        .relative_path
                        .to_ascii_lowercase()
                        .ends_with(".wasm");
                if is_wasm && artifact.encryption.is_none() {
                    return Err(format!(
                        "schema v3 WASM artifact {:?} must be encrypted",
                        artifact.name
                    ));
                }
                if let Some(encryption) = &artifact.encryption {
                    encryption.validate()?;
                    if encryption.ciphertext_sha256 != artifact.sha256_hex
                        || encryption.ciphertext_size != artifact.size_bytes
                    {
                        return Err(format!(
                            "encrypted descriptor for {:?} does not match ciphertext digest/size",
                            artifact.name
                        ));
                    }
                }
            } else if artifact.encryption.is_some() {
                return Err(
                    "encrypted artifact descriptors require release manifest schema v3".into(),
                );
            }
        }
        let mut dependency_names = std::collections::BTreeSet::new();
        for dependency in &self.dependencies {
            if dependency.name.trim().is_empty()
                || dependency.version.trim().is_empty()
                || !dependency_names.insert((&dependency.name, &dependency.version))
            {
                return Err(format!(
                    "dependency identity is empty or duplicated: {:?}@{:?}",
                    dependency.name, dependency.version
                ));
            }
            validate_sha256(&dependency.sha256_hex, "dependency digest")?;
        }
        for reference in [self.sbom.as_ref(), self.provenance.as_ref()]
            .into_iter()
            .flatten()
        {
            validate_relative_path(&reference.relative_path)?;
            validate_sha256(&reference.sha256_hex, "evidence digest")?;
        }
        let mut key_ids = std::collections::BTreeSet::new();
        for signature in &self.signatures.signatures {
            if signature.key_id.trim().is_empty() || !key_ids.insert(signature.key_id.as_str()) {
                return Err(format!(
                    "signature key id is empty or duplicated: {:?}",
                    signature.key_id
                ));
            }
        }
        Ok(())
    }
}

pub fn validate_sha256(value: &str, label: &str) -> Result<(), String> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(format!(
            "{label} must be exactly 64 lowercase hexadecimal characters"
        ));
    }
    Ok(())
}

pub fn validate_relative_path(value: &str) -> Result<(), String> {
    if value.is_empty()
        || value.starts_with('/')
        || value.starts_with('\\')
        || value.contains('\\')
        || value.contains('\0')
    {
        return Err(format!(
            "release path is not a safe relative path: {value:?}"
        ));
    }
    if value.as_bytes().get(1) == Some(&b':') {
        return Err(format!("release path contains a drive prefix: {value:?}"));
    }
    let parts: Vec<&str> = value.split('/').collect();
    if parts
        .iter()
        .any(|part| part.is_empty() || *part == "." || *part == "..")
    {
        return Err(format!(
            "release path contains an unsafe component: {value:?}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod digest_tests {
    use super::validate_sha256;

    #[test]
    fn sha256_encoding_is_canonical_lowercase_hex() {
        assert!(validate_sha256(&"0123456789abcdef".repeat(4), "fixture").is_ok());
        assert!(validate_sha256(&"ABCDEF0123456789".repeat(4), "fixture").is_err());
        assert!(validate_sha256(&"g".repeat(64), "fixture").is_err());
    }
}
