//! Install manifest (W8/D18): the contract between a GitHub Release, the
//! shell installers and `kelson self-update --check`.
//!
//! Schema 1 retains a line-oriented representation for shell compatibility:
//! top-level scalar fields own one line and each asset is one line. Before an
//! installer consumes any field, however, its detached signature and the
//! complete JSON structure are verified by the shared Python/OpenSSL helper.
//! The serde round trip keeps the stable line shape asserted by
//! `every_asset_is_one_line_and_round_trips`.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use eghil_foundation::AppError;
use eghil_integrity::signature::{self, SignatureEnvelope, TrustRoot};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::sha256_hex;

/// Bumped only when the field set changes incompatibly. Installers refuse an
/// unknown schema instead of guessing.
pub const INSTALL_MANIFEST_SCHEMA: u32 = 1;

/// The file name both the release job and the installers use.
pub const INSTALL_MANIFEST_FILE: &str = "install-manifest.json";

/// `latest` resolves to the newest published GitHub Release, so unpinned
/// installs and `self-update --check` never guess a tag.
pub const DEFAULT_RELEASE_BASE: &str =
    "https://github.com/kitretsusaisama/kelson/releases/latest/download";

/// One archive format the installers can unpack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArchiveKind {
    #[serde(rename = "tar.gz")]
    TarGz,
    Zip,
}

impl ArchiveKind {
    pub fn extension(self) -> &'static str {
        match self {
            ArchiveKind::TarGz => "tar.gz",
            ArchiveKind::Zip => "zip",
        }
    }

    /// The binary name inside the archive (`kelson`, or `kelson.exe`).
    pub fn binary(self) -> &'static str {
        match self {
            ArchiveKind::TarGz => "kelson",
            ArchiveKind::Zip => "kelson.exe",
        }
    }
}

/// A release target the matrix builds and the installers can detect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallTarget {
    pub triple: &'static str,
    pub kind: ArchiveKind,
    pub min_os: &'static str,
}

/// The build matrix's contract. `xtask dist-manifest` fails on an archive
/// outside this list, so a matrix typo cannot ship an uninstallable release.
pub const SUPPORTED_TARGETS: &[InstallTarget] = &[
    InstallTarget {
        triple: "x86_64-unknown-linux-gnu",
        kind: ArchiveKind::TarGz,
        min_os: "glibc 2.31",
    },
    InstallTarget {
        triple: "aarch64-unknown-linux-gnu",
        kind: ArchiveKind::TarGz,
        min_os: "glibc 2.31",
    },
    InstallTarget {
        triple: "x86_64-unknown-linux-musl",
        kind: ArchiveKind::TarGz,
        min_os: "static (musl)",
    },
    InstallTarget {
        triple: "aarch64-unknown-linux-musl",
        kind: ArchiveKind::TarGz,
        min_os: "static (musl)",
    },
    InstallTarget {
        triple: "x86_64-apple-darwin",
        kind: ArchiveKind::TarGz,
        min_os: "macOS 10.15",
    },
    InstallTarget {
        triple: "aarch64-apple-darwin",
        kind: ArchiveKind::TarGz,
        min_os: "macOS 11",
    },
    InstallTarget {
        triple: "x86_64-pc-windows-msvc",
        kind: ArchiveKind::Zip,
        min_os: "Windows 10",
    },
];

pub fn install_target(triple: &str) -> Option<InstallTarget> {
    SUPPORTED_TARGETS
        .iter()
        .copied()
        .find(|t| t.triple == triple)
}

/// The expected asset file name — shared so a generator and an installer
/// cannot disagree about what a release names its archive.
pub fn asset_file_name(version: &str, triple: &str, kind: ArchiveKind) -> String {
    format!("kelson-{version}-{triple}.{}", kind.extension())
}

/// One downloadable archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallAsset {
    pub target: String,
    pub kind: ArchiveKind,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub min_os: String,
    pub binary: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
}

/// The fused package's declared capability model, carried so an operator can
/// diff what a release attests against what the application boots with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalBudget {
    pub used: u64,
    pub budget: u64,
}

/// A release-side evidence file (the CycloneDX SBOM) recorded by digest.
/// The installers fetch `file` from the release root and refuse when the
/// bytes hash to anything but `sha256`: the manifest names the evidence, it
/// does not merely advertise its existence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceRef {
    pub file: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallManifest {
    pub schema: u32,
    pub version: String,
    pub tag: String,
    pub channel: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub capabilities: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_budget: Option<ExternalBudget>,
    /// The SBOM this release ships, named by digest (None on manifests
    /// produced before evidence was emitted, and on non-release builds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sbom: Option<EvidenceRef>,
    pub assets: Vec<InstallAsset>,
}

impl InstallManifest {
    pub fn asset_for(&self, triple: &str) -> Option<&InstallAsset> {
        self.assets.iter().find(|a| a.target == triple)
    }

    /// Structural release validation. This does not cryptographically verify
    /// signatures; use `verify_install_release_strict` for release acceptance.
    pub fn validate(&self) -> Result<(), AppError> {
        if self.schema != INSTALL_MANIFEST_SCHEMA
            || !release_id_ok(&self.version)
            || !release_tag_ok(&self.tag)
            || self.channel.trim().is_empty()
            || self.assets.is_empty()
        {
            return Err(AppError::validation(
                "install manifest schema, identity, channel or asset set is invalid",
            ));
        }
        if let Some(budget) = &self.external_budget {
            if budget.used > budget.budget {
                return Err(AppError::validation(
                    "install manifest external dependency budget is invalid or exceeded",
                ));
            }
        }
        let mut targets = std::collections::BTreeSet::new();
        let mut evidence_names = std::collections::BTreeSet::new();
        evidence_names.insert(INSTALL_MANIFEST_FILE.to_string());
        for asset in &self.assets {
            if install_target(&asset.target).is_none() || !targets.insert(asset.target.as_str()) {
                return Err(AppError::validation(format!(
                    "unsupported or duplicate install target {:?}",
                    asset.target
                )));
            }
            if asset.url.trim().is_empty()
                || !(asset.url.starts_with("https://") || asset.url.starts_with("http://"))
                || asset
                    .url
                    .bytes()
                    .any(|b| b.is_ascii_control() || matches!(b, b' ' | b'\"' | b'\\'))
            {
                return Err(AppError::validation(format!(
                    "asset URL for {:?} is invalid",
                    asset.target
                )));
            }
            if asset.sha256.len() != 64
                || !asset
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                || asset.size == 0
                || asset.min_os.trim().is_empty()
            {
                return Err(AppError::validation(format!(
                    "asset digest/size/platform metadata for {:?} is invalid",
                    asset.target
                )));
            }
            let expected = install_target(&asset.target).expect("validated target");
            let expected_name = asset_file_name(&self.version, &asset.target, asset.kind);
            if !evidence_names.insert(expected_name.clone()) {
                return Err(AppError::validation(format!(
                    "duplicate release evidence filename {expected_name:?}"
                )));
            }
            if asset.kind != expected.kind
                || asset.binary != asset.kind.binary()
                || !asset.url.ends_with(&format!("/{expected_name}"))
            {
                return Err(AppError::validation(format!(
                    "archive/binary/URL identity mismatch for {:?}",
                    asset.target
                )));
            }
            if !asset.capabilities.is_empty() && asset.capabilities != self.features {
                return Err(AppError::validation(format!(
                    "asset capability declaration differs from manifest features for {:?}",
                    asset.target
                )));
            }
            let unique_capabilities: std::collections::BTreeSet<_> =
                asset.capabilities.iter().collect();
            if unique_capabilities.len() != asset.capabilities.len() {
                return Err(AppError::validation(format!(
                    "duplicate asset capabilities for {:?}",
                    asset.target
                )));
            }
        }
        if targets.len() != SUPPORTED_TARGETS.len() {
            return Err(AppError::validation(format!(
                "install manifest target matrix is incomplete: {} of {} supported targets are present",
                targets.len(), SUPPORTED_TARGETS.len()
            )));
        }
        if let Some(sbom) = &self.sbom {
            if !evidence_names.insert(sbom.file.clone()) {
                return Err(AppError::validation(format!(
                    "duplicate release evidence filename {:?}",
                    sbom.file
                )));
            }
            if sbom.file.is_empty()
                || !sbom.file.as_bytes()[0].is_ascii_alphanumeric()
                || sbom.file.contains(['/', '\\'])
                || !sbom
                    .file
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
                || sbom.sha256.len() != 64
                || !sbom
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(AppError::validation(
                    "install manifest SBOM reference is invalid",
                ));
            }
        }
        let unique_features: std::collections::BTreeSet<_> = self.features.iter().collect();
        if unique_features.len() != self.features.len()
            || self.features.iter().any(|v| v.trim().is_empty())
        {
            return Err(AppError::validation(
                "install manifest feature set is empty/duplicated",
            ));
        }
        for (name, values) in &self.capabilities {
            let unique: std::collections::BTreeSet<_> = values.iter().collect();
            if name.trim().is_empty()
                || unique.len() != values.len()
                || values.iter().any(|v| v.trim().is_empty())
            {
                return Err(AppError::validation(format!(
                    "install manifest capability group {name:?} is invalid"
                )));
            }
        }
        Ok(())
    }
}

/// Inputs the release job supplies; everything else is derived from the
/// archives on disk.
#[derive(Debug, Clone)]
pub struct ManifestInputs {
    pub version: String,
    pub tag: String,
    pub channel: String,
    pub base_url: String,
    pub features: Vec<String>,
    pub capabilities: BTreeMap<String, Vec<String>>,
    pub external_budget: Option<ExternalBudget>,
    /// File name of the SBOM inside the dist directory. The digest is
    /// derived here from the bytes, never trusted from the caller.
    pub sbom: Option<String>,
}

/// Resolve an evidence file name to its digest. Evidence lives directly in
/// the release root, so a name with a path separator (or a dot-dot) is
/// refused instead of resolved.
pub fn evidence_ref(dist: &Path, label: &str, file: &str) -> Result<EvidenceRef, AppError> {
    if file.is_empty()
        || file.contains(['/', '\\'])
        || file == "."
        || file == ".."
        || file.starts_with('.')
    {
        return Err(AppError::validation(format!(
            "install manifest: {label} file {file:?} must be a plain file name"
        )));
    }
    let path = dist.join(file);
    let bytes = std::fs::read(&path).map_err(|e| {
        AppError::validation(format!(
            "install manifest: {label} {} is missing or unreadable: {e}",
            path.display()
        ))
    })?;
    if bytes.is_empty() {
        return Err(AppError::validation(format!(
            "install manifest: {label} {} is empty",
            path.display()
        )));
    }
    Ok(EvidenceRef {
        file: file.to_string(),
        sha256: sha256_hex(&bytes),
    })
}

/// A version string may not carry a path separator: it becomes an archive and
/// file name, so it must stay a single path segment.
fn release_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'))
}

/// A release tag is a *git* tag, and the release convention in this repository
/// is `kelson/platform-v0.1.0` (see the `just changelog` example in the
/// justfile). Rejecting `/` therefore rejected every tag the project actually
/// produces. The tag is only ever compared for equality and embedded as JSON,
/// never used as a path component, so the path-segment rule does not apply.
/// Everything else `release_id_ok` rejects stays rejected, including control
/// characters and whitespace.
fn release_tag_ok(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('/')
        && !value.ends_with('/')
        && !value.contains("//")
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_' | '/'))
}

/// Fail-closed generator: every supported target must have a non-empty
/// archive of the exact expected name, and no archive for an unsupported
/// target may be present (its bytes would otherwise never be installable).
pub fn generate_install_manifest(
    dist: &Path,
    inputs: &ManifestInputs,
) -> Result<InstallManifest, AppError> {
    if !release_id_ok(&inputs.version) {
        return Err(AppError::validation(format!(
            "install manifest: version {:?} is not a release identifier",
            inputs.version
        )));
    }
    let base = inputs.base_url.trim_end_matches('/');
    if !(base.starts_with("https://") || base.starts_with("http://")) {
        return Err(AppError::validation(format!(
            "install manifest: base URL {base:?} must be http(s)"
        )));
    }
    if base.contains(['"', ' ', '\\']) {
        return Err(AppError::validation(
            "install manifest: base URL contains a character schema 1 cannot carry",
        ));
    }

    let mut assets = Vec::with_capacity(SUPPORTED_TARGETS.len());
    let mut expected_names = std::collections::BTreeSet::new();
    for target in SUPPORTED_TARGETS {
        let name = asset_file_name(&inputs.version, target.triple, target.kind);
        expected_names.insert(name.clone());
        let path = dist.join(&name);
        let bytes = std::fs::read(&path).map_err(|e| {
            AppError::validation(format!(
                "install manifest: {} is missing or unreadable: {e}",
                path.display()
            ))
        })?;
        if bytes.is_empty() {
            return Err(AppError::validation(format!(
                "install manifest: {} is empty",
                path.display()
            )));
        }
        assets.push(InstallAsset {
            target: target.triple.to_string(),
            kind: target.kind,
            url: format!("{base}/{name}"),
            sha256: sha256_hex(&bytes),
            size: bytes.len() as u64,
            min_os: target.min_os.to_string(),
            binary: target.kind.binary().to_string(),
            capabilities: inputs.features.clone(),
        });
    }

    if let Ok(entries) = std::fs::read_dir(dist) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(&format!("kelson-{}-", inputs.version))
                && !expected_names.contains(&name)
            {
                return Err(AppError::validation(format!(
                    "install manifest: {} is not an archive of a supported target \
                     (matrix and SUPPORTED_TARGETS disagree)",
                    entry.path().display()
                )));
            }
        }
    }

    // Evidence is resolved here, from the bytes on disk: a manifest cannot
    // name an SBOM the release does not actually ship.
    let sbom = match inputs.sbom.as_deref() {
        Some(file) => Some(evidence_ref(dist, "sbom", file)?),
        None => None,
    };

    Ok(InstallManifest {
        schema: INSTALL_MANIFEST_SCHEMA,
        version: inputs.version.clone(),
        tag: inputs.tag.clone(),
        channel: inputs.channel.clone(),
        features: inputs.features.clone(),
        capabilities: inputs.capabilities.clone(),
        external_budget: inputs.external_budget.clone(),
        sbom,
        assets,
    })
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).expect("a str always serializes")
}

/// Schema 1 writer: one top-level field per line, one asset per line.
pub fn write_install_manifest(path: &Path, manifest: &InstallManifest) -> Result<(), AppError> {
    manifest.validate()?;
    if manifest.schema != INSTALL_MANIFEST_SCHEMA {
        return Err(AppError::validation(format!(
            "install manifest: refusing to write schema {} (this build writes {INSTALL_MANIFEST_SCHEMA})",
            manifest.schema
        )));
    }
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!("  \"schema\": {},\n", manifest.schema));
    out.push_str(&format!(
        "  \"version\": {},\n",
        json_string(&manifest.version)
    ));
    out.push_str(&format!("  \"tag\": {},\n", json_string(&manifest.tag)));
    out.push_str(&format!(
        "  \"channel\": {},\n",
        json_string(&manifest.channel)
    ));
    out.push_str(&format!(
        "  \"features\": [{}],\n",
        manifest
            .features
            .iter()
            .map(|f| json_string(f))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    out.push_str(&format!(
        "  \"capabilities\": {},\n",
        serde_json::to_string(&manifest.capabilities).expect("a BTreeMap of vectors serializes")
    ));
    match &manifest.external_budget {
        Some(budget) => out.push_str(&format!(
            "  \"external_budget\": {{\"used\": {}, \"budget\": {}}},\n",
            budget.used, budget.budget
        )),
        None => out.push_str("  \"external_budget\": null,\n"),
    }
    match &manifest.sbom {
        Some(sbom) => out.push_str(&format!(
            "  \"sbom\": {{\"file\": {}, \"sha256\": {}}},\n",
            json_string(&sbom.file),
            json_string(&sbom.sha256)
        )),
        None => out.push_str("  \"sbom\": null,\n"),
    }
    out.push_str("  \"assets\": [\n");
    for (i, asset) in manifest.assets.iter().enumerate() {
        let line = serde_json::to_string(asset).expect("an asset always serializes");
        let comma = if i + 1 == manifest.assets.len() {
            ""
        } else {
            ","
        };
        out.push_str(&format!("    {line}{comma}\n"));
    }
    out.push_str("  ]\n}\n");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            AppError::internal(format!(
                "install manifest: cannot create {}: {e}",
                parent.display()
            ))
        })?;
    }
    std::fs::write(path, out).map_err(|e| {
        AppError::internal(format!(
            "install manifest: cannot write {}: {e}",
            path.display()
        ))
    })
}

pub fn parse_install_manifest(raw: &str) -> Result<InstallManifest, AppError> {
    let manifest: InstallManifest = serde_json::from_str(raw)
        .map_err(|e| AppError::validation(format!("install manifest is invalid JSON: {e}")))?;
    if manifest.schema != INSTALL_MANIFEST_SCHEMA {
        return Err(AppError::validation(format!(
            "install manifest schema {} is not supported by this kelson (expects {INSTALL_MANIFEST_SCHEMA})",
            manifest.schema
        )));
    }
    manifest.validate()?;
    Ok(manifest)
}

pub fn read_install_manifest(path: &Path) -> Result<InstallManifest, AppError> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| AppError::validation(format!("install manifest {}: {e}", path.display())))?;
    parse_install_manifest(&raw)
}

// ------------------------------------------------------- release evidence

/// What a release subject's bytes say about the release that shipped them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvidenceStatus {
    /// The bytes hash to what the release says they hash to.
    Verified,
    /// The subject is not in the release at all. "Cannot tell" is never
    /// folded into a pass: a missing subject is reported as missing.
    Missing,
    /// The subject is present but its bytes disagree with the release.
    Mismatch { expected: String, actual: String },
}

/// Which role a subject plays in the evidence chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubjectKind {
    Archive,
    Sbom,
    Manifest,
    Provenance,
    CapabilityNotes,
}

impl SubjectKind {
    pub fn label(self) -> &'static str {
        match self {
            SubjectKind::Archive => "archive",
            SubjectKind::Sbom => "sbom",
            SubjectKind::Manifest => "manifest",
            SubjectKind::Provenance => "provenance",
            SubjectKind::CapabilityNotes => "capability notes",
        }
    }
}

/// One subject of the chain and its verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubjectVerdict {
    pub name: String,
    pub kind: SubjectKind,
    pub status: EvidenceStatus,
}

/// The whole chain: the install manifest, the SBOM it names, every archive,
/// the capability notes they carry and the provenance statement that ties
/// them together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseEvidence {
    pub subjects: Vec<SubjectVerdict>,
    /// True when a provenance statement was found and every subject it must
    /// name was named with the right digest.
    pub provenance_verified: bool,
    /// True when a trust root was supplied and the statement's detached
    /// signature was demanded and verified (ADR 0034). False means the
    /// chain is digest-only — reported, never presented as a signature pass.
    pub signature_checked: bool,
}

impl ReleaseEvidence {
    /// Subjects whose bytes disagree with the release.
    pub fn mismatches(&self) -> usize {
        self.subjects
            .iter()
            .filter(|s| matches!(s.status, EvidenceStatus::Mismatch { .. }))
            .count()
    }

    /// Subjects the release does not ship at all.
    pub fn missing(&self) -> usize {
        self.subjects
            .iter()
            .filter(|s| matches!(s.status, EvidenceStatus::Missing))
            .count()
    }

    /// Is the chain complete? A missing provenance statement is only fatal
    /// when the caller demands one; a missing SBOM always is, because the
    /// manifest declares it.
    pub fn is_complete(&self, require_provenance: bool) -> bool {
        let fatal_missing = self
            .subjects
            .iter()
            .any(|s| s.status == EvidenceStatus::Missing && s.kind != SubjectKind::Provenance);
        !fatal_missing
            && self.mismatches() == 0
            && (!require_provenance || self.provenance_verified)
    }
}

/// JSON value deserializer that rejects duplicate object keys at every depth.
/// `serde_json::Value` by itself keeps the last duplicate member, which could
/// make the Rust verifier interpret signed SLSA bytes differently from the
/// strict Unix/Windows installer verifier.
#[derive(Debug)]
struct StrictJsonValue(serde_json::Value);

impl<'de> Deserialize<'de> for StrictJsonValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct StrictValueVisitor;

        impl<'de> Visitor<'de> for StrictValueVisitor {
            type Value = StrictJsonValue;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON value without duplicate object members")
            }

            fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(StrictJsonValue(serde_json::Value::Bool(value)))
            }

            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(StrictJsonValue(serde_json::Value::Number(value.into())))
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(StrictJsonValue(serde_json::Value::Number(value.into())))
            }

            fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                let number = serde_json::Number::from_f64(value)
                    .ok_or_else(|| E::custom("non-finite JSON number is invalid"))?;
                Ok(StrictJsonValue(serde_json::Value::Number(number)))
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(StrictJsonValue(serde_json::Value::String(value.to_owned())))
            }

            fn visit_string<E>(self, value: String) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(StrictJsonValue(serde_json::Value::String(value)))
            }

            fn visit_unit<E>(self) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(StrictJsonValue(serde_json::Value::Null))
            }

            fn visit_none<E>(self) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(StrictJsonValue(serde_json::Value::Null))
            }

            fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
            where
                D: Deserializer<'de>,
            {
                StrictJsonValue::deserialize(deserializer)
            }

            fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut values = Vec::new();
                while let Some(value) = sequence.next_element::<StrictJsonValue>()? {
                    values.push(value.0);
                }
                Ok(StrictJsonValue(serde_json::Value::Array(values)))
            }

            fn visit_map<A>(self, mut object: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut values = serde_json::Map::new();
                while let Some(key) = object.next_key::<String>()? {
                    if values.contains_key(&key) {
                        return Err(de::Error::custom(format!(
                            "duplicate JSON object member {key:?}"
                        )));
                    }
                    let value = object.next_value::<StrictJsonValue>()?;
                    values.insert(key, value.0);
                }
                Ok(StrictJsonValue(serde_json::Value::Object(values)))
            }
        }

        deserializer.deserialize_any(StrictValueVisitor)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InTotoStatementV1 {
    #[serde(rename = "_type")]
    statement_type: String,
    subject: Vec<InTotoSubjectV1>,
    #[serde(rename = "predicateType")]
    predicate_type: String,
    predicate: serde_json::Value,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InTotoSubjectV1 {
    name: String,
    digest: BTreeMap<String, String>,
}

/// Validate the signed SLSA statement as structured JSON and require its exact
/// subject set to match the already-validated installer manifest.
fn validate_slsa_statement(
    raw: &str,
    manifest_sha: &str,
    manifest: &InstallManifest,
) -> Result<(), String> {
    let parsed: StrictJsonValue = serde_json::from_str(raw)
        .map_err(|error| format!("provenance is not a strict JSON document: {error}"))?;
    let statement: InTotoStatementV1 = serde_json::from_value(parsed.0)
        .map_err(|error| format!("provenance is not a valid in-toto statement: {error}"))?;
    if statement.statement_type != "https://in-toto.io/Statement/v1"
        || statement.predicate_type != "https://slsa.dev/provenance/v1"
    {
        return Err("provenance is not an in-toto Statement v1 / SLSA v1 statement".into());
    }
    let build_definition = statement
        .predicate
        .get("buildDefinition")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "SLSA predicate has no buildDefinition object".to_string())?;
    let build_type = build_definition
        .get("buildType")
        .and_then(serde_json::Value::as_str);
    if build_type != Some("https://kelson.dev/buildtypes/fused-release/v1") {
        return Err("SLSA provenance buildType is missing or unsupported".into());
    }
    let external = build_definition
        .get("externalParameters")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "SLSA buildDefinition has no externalParameters object".to_string())?;
    let internal = build_definition
        .get("internalParameters")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "SLSA buildDefinition has no internalParameters object".to_string())?;
    let dependencies = build_definition
        .get("resolvedDependencies")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "SLSA buildDefinition has no resolvedDependencies array".to_string())?;
    if external.get("version").and_then(serde_json::Value::as_str)
        != Some(manifest.version.as_str())
        || external.get("tag").and_then(serde_json::Value::as_str) != Some(manifest.tag.as_str())
        || external.get("channel").and_then(serde_json::Value::as_str)
            != Some(manifest.channel.as_str())
        || external.get("features") != Some(&serde_json::json!(manifest.features))
        || external.get("capabilities") != Some(&serde_json::json!(manifest.capabilities))
    {
        return Err(
            "SLSA external release identity/features do not match the signed installer manifest"
                .into(),
        );
    }

    let sbom = manifest
        .sbom
        .as_ref()
        .ok_or_else(|| "signed installer manifest does not declare an SBOM".to_string())?;
    let internal_manifest = internal
        .get("installManifest")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "SLSA internalParameters has no installManifest reference".to_string())?;
    if internal_manifest
        .get("file")
        .and_then(serde_json::Value::as_str)
        != Some(INSTALL_MANIFEST_FILE)
        || internal_manifest
            .get("sha256")
            .and_then(serde_json::Value::as_str)
            != Some(manifest_sha)
    {
        return Err(
            "SLSA internal install-manifest reference does not match the signed manifest".into(),
        );
    }
    let internal_sbom = internal
        .get("sbom")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "SLSA internalParameters has no SBOM reference".to_string())?;
    if internal_sbom
        .get("file")
        .and_then(serde_json::Value::as_str)
        != Some(sbom.file.as_str())
        || internal_sbom
            .get("sha256")
            .and_then(serde_json::Value::as_str)
            != Some(sbom.sha256.as_str())
    {
        return Err("SLSA internal SBOM reference does not match the signed manifest".into());
    }

    let mut dependency_map = BTreeMap::new();
    for dependency in dependencies {
        let dependency = dependency
            .as_object()
            .ok_or_else(|| "SLSA resolvedDependencies entries must be objects".to_string())?;
        let name = dependency
            .get("name")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "SLSA resolvedDependencies entry has no name".to_string())?;
        let uri = dependency
            .get("uri")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("SLSA dependency {name:?} has no URI"))?;
        let digest = dependency
            .get("digest")
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| format!("SLSA dependency {name:?} has no digest object"))?;
        if digest.len() != 1 || uri != format!("file:{name}") {
            return Err(format!(
                "SLSA dependency {name:?} has an unexpected URI or digest algorithm"
            ));
        }
        let sha = digest
            .get("sha256")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("SLSA dependency {name:?} has no sha256 digest"))?;
        if dependency_map
            .insert(name.to_string(), sha.to_string())
            .is_some()
        {
            return Err(format!("SLSA resolvedDependencies repeats {name:?}"));
        }
    }
    let expected_dependencies = BTreeMap::from([
        (INSTALL_MANIFEST_FILE.to_string(), manifest_sha.to_string()),
        (sbom.file.clone(), sbom.sha256.clone()),
    ]);
    if dependency_map != expected_dependencies {
        return Err("SLSA resolvedDependencies do not match the signed manifest and SBOM".into());
    }

    let run_details = statement
        .predicate
        .get("runDetails")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "SLSA predicate has no runDetails object".to_string())?;
    let builder = run_details
        .get("builder")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "SLSA runDetails has no builder object".to_string())?;
    if builder
        .get("id")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .is_none()
    {
        return Err("SLSA runDetails has no builder identity".into());
    }
    let metadata = run_details
        .get("metadata")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "SLSA runDetails has no metadata object".to_string())?;
    for field in ["invocationId", "startedOn", "finishedOn"] {
        if metadata
            .get(field)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .is_none()
        {
            return Err(format!("SLSA runDetails metadata is missing {field}"));
        }
    }
    if run_details
        .get("byproducts")
        .and_then(serde_json::Value::as_array)
        .is_none()
    {
        return Err("SLSA runDetails byproducts must be an array".into());
    }

    let mut actual = BTreeMap::new();
    for subject in statement.subject {
        if subject.digest.len() != 1 {
            return Err(format!(
                "provenance subject {:?} must carry exactly one digest algorithm (sha256)",
                subject.name
            ));
        }
        let digest = subject
            .digest
            .get("sha256")
            .ok_or_else(|| format!("provenance subject {:?} has no sha256 digest", subject.name))?;
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(format!(
                "provenance subject {:?} has an invalid sha256 digest",
                subject.name
            ));
        }
        if actual
            .insert(subject.name.clone(), digest.clone())
            .is_some()
        {
            return Err(format!(
                "provenance repeats subject name {:?}",
                subject.name
            ));
        }
    }

    let mut expected = BTreeMap::new();
    expected.insert(INSTALL_MANIFEST_FILE.to_string(), manifest_sha.to_string());
    expected.insert(sbom.file.clone(), sbom.sha256.clone());
    for asset in &manifest.assets {
        let name = asset_file_name(&manifest.version, &asset.target, asset.kind);
        expected.insert(name, asset.sha256.clone());
    }
    if actual != expected {
        let missing: Vec<_> = expected
            .iter()
            .filter(|(name, digest)| actual.get(*name) != Some(*digest))
            .map(|(name, _)| name.clone())
            .collect();
        let unexpected: Vec<_> = actual
            .keys()
            .filter(|name| !expected.contains_key(*name))
            .cloned()
            .collect();
        return Err(format!(
            "SLSA subject set differs from signed manifest (missing/mismatched={missing:?}, unexpected={unexpected:?})"
        ));
    }
    Ok(())
}

/// Verify a published release's evidence chain, read-only.
///
/// The chain is: the install manifest names the SBOM by digest; every
/// archive's bytes hash to the manifest's digest; the provenance statement
/// names the manifest, the SBOM and every archive by digest. A subject that
/// is absent is reported as absent — the verdict is never "probably fine".
///
/// When `trust` is supplied (ADR 0034), the statement's detached
/// `<statement>.sig` is required and must verify against that root; a
/// missing or invalid signature fails the provenance subject. `None` keeps
/// the digest-only chain and reports `signature_checked = false`.
pub fn verify_install_release(
    dist: &Path,
    manifest_path: &Path,
    manifest: &InstallManifest,
    trust: Option<&TrustRoot>,
) -> Result<ReleaseEvidence, AppError> {
    let mut subjects: Vec<SubjectVerdict> = Vec::new();

    let manifest_bytes = std::fs::read(manifest_path).map_err(|e| {
        AppError::validation(format!("install manifest {}: {e}", manifest_path.display()))
    })?;
    let manifest_sha = sha256_hex(&manifest_bytes);
    // A trust-root supplied by the caller turns manifest verification into a
    // cryptographic check, not merely a digest chain. The manifest controls
    // every archive URL and digest, so it must be signed independently of the
    // provenance statement that records its digest.
    let manifest_signature_status = match trust {
        None => EvidenceStatus::Verified,
        Some(trust) => {
            let sidecar = signature::signature_path(manifest_path);
            match std::fs::read_to_string(&sidecar) {
                Ok(raw) => match SignatureEnvelope::parse(&raw) {
                    Ok(envelope) if trust.is_authorized_for_role("release", &envelope.key_id) => {
                        match envelope.verify(trust, &manifest_bytes) {
                            Ok(()) => EvidenceStatus::Verified,
                            Err(error) => EvidenceStatus::Mismatch {
                                expected:
                                    "valid Ed25519 install-manifest signature from release role"
                                        .into(),
                                actual: error.to_string(),
                            },
                        }
                    }
                    Ok(envelope) => EvidenceStatus::Mismatch {
                        expected: "manifest signer authorized for release role".into(),
                        actual: format!(
                            "key {:?} is not assigned to release role",
                            envelope.key_id
                        ),
                    },
                    Err(error) => EvidenceStatus::Mismatch {
                        expected: "valid detached manifest signature envelope".into(),
                        actual: error.to_string(),
                    },
                },
                Err(_error) => EvidenceStatus::Missing,
            }
        }
    };
    subjects.push(SubjectVerdict {
        name: INSTALL_MANIFEST_FILE.to_string(),
        kind: SubjectKind::Manifest,
        status: manifest_signature_status,
    });

    for asset in &manifest.assets {
        let name = asset_file_name(&manifest.version, &asset.target, asset.kind);
        let path = dist.join(&name);
        let status = match std::fs::read(&path) {
            Ok(bytes) => {
                let actual = sha256_hex(&bytes);
                if actual == asset.sha256 && bytes.len() as u64 == asset.size {
                    EvidenceStatus::Verified
                } else {
                    EvidenceStatus::Mismatch {
                        expected: asset.sha256.clone(),
                        actual,
                    }
                }
            }
            Err(_) => EvidenceStatus::Missing,
        };
        subjects.push(SubjectVerdict {
            name,
            kind: SubjectKind::Archive,
            status,
        });
    }

    // The capability notes travel with the assets: every archive must carry
    // the manifest's declared feature set, or an operator cannot tell what
    // the binary they are about to deploy actually contains.
    let notes_match = manifest
        .assets
        .iter()
        .all(|asset| asset.capabilities == manifest.features);
    subjects.push(SubjectVerdict {
        name: format!("{} feature(s)", manifest.features.len()),
        kind: SubjectKind::CapabilityNotes,
        status: if notes_match {
            EvidenceStatus::Verified
        } else {
            EvidenceStatus::Mismatch {
                expected: manifest.features.join(","),
                actual: "assets carry a different feature set".to_string(),
            }
        },
    });

    if let Some(sbom) = &manifest.sbom {
        let path = dist.join(&sbom.file);
        let status = match std::fs::read(&path) {
            Ok(bytes) => {
                let actual = sha256_hex(&bytes);
                if actual == sbom.sha256 {
                    EvidenceStatus::Verified
                } else {
                    EvidenceStatus::Mismatch {
                        expected: sbom.sha256.clone(),
                        actual,
                    }
                }
            }
            Err(_) => EvidenceStatus::Missing,
        };
        subjects.push(SubjectVerdict {
            name: sbom.file.clone(),
            kind: SubjectKind::Sbom,
            status,
        });
    }

    let provenance_name = format!("kelson-{}.intoto.json", manifest.version);
    let provenance_path = dist.join(&provenance_name);
    let mut provenance_verified = false;
    let provenance_status = match std::fs::read_to_string(&provenance_path) {
        Ok(text) => {
            let validation = validate_slsa_statement(&text, &manifest_sha, manifest);
            let mut missing = validation.err();
            // A supplied trust root also requires a detached signature over
            // the exact provenance bytes and a signer assigned to `release`.
            if missing.is_none() {
                if let Some(trust) = trust {
                    let sig_path = signature::signature_path(&provenance_path);
                    let verdict = std::fs::read(&provenance_path)
                        .map_err(|e| e.to_string())
                        .and_then(|bytes| {
                            let envelope = std::fs::read_to_string(&sig_path).map_err(|e| {
                                format!("no signature at {}: {e}", sig_path.display())
                            })?;
                            let envelope =
                                SignatureEnvelope::parse(&envelope).map_err(|e| e.to_string())?;
                            if !trust.is_authorized_for_role("release", &envelope.key_id) {
                                return Err(format!(
                                    "key {:?} is not assigned to release role",
                                    envelope.key_id
                                ));
                            }
                            envelope.verify(trust, &bytes).map_err(|e| e.to_string())
                        });
                    if let Err(reason) = verdict {
                        missing = Some(format!("the signature is not valid: {reason}"));
                    }
                }
            }
            match missing {
                None => {
                    provenance_verified = true;
                    EvidenceStatus::Verified
                }
                Some(reason) => EvidenceStatus::Mismatch {
                    expected: "a statement naming every subject".to_string(),
                    actual: reason,
                },
            }
        }
        Err(_) => EvidenceStatus::Missing,
    };
    subjects.push(SubjectVerdict {
        name: provenance_name,
        kind: SubjectKind::Provenance,
        status: provenance_status,
    });

    Ok(ReleaseEvidence {
        subjects,
        provenance_verified,
        signature_checked: trust.is_some(),
    })
}

/// Production acceptance gate: all declared bytes must match; the exact
/// install-manifest bytes and provenance statement must both carry valid
/// Ed25519 signatures from keys pinned to the `release` trust-root role; SBOM
/// evidence must be present. Digest-only mode is not release authorization.
pub fn verify_install_release_strict(
    dist: &Path,
    manifest_path: &Path,
    manifest: &InstallManifest,
    trust: &TrustRoot,
) -> Result<ReleaseEvidence, AppError> {
    manifest.validate()?;
    if trust.policy_mode() != signature::TrustPolicyMode::Enforce {
        return Err(AppError::validation(
            "strict release acceptance requires trust policy mode=\"enforce\"; record-only trust roots are diagnostic only",
        ));
    }
    if manifest.sbom.is_none() {
        return Err(AppError::validation(
            "strict release acceptance requires an SBOM reference",
        ));
    }
    if manifest
        .assets
        .iter()
        .any(|asset| !asset.url.starts_with("https://"))
    {
        return Err(AppError::validation(
            "strict release acceptance requires HTTPS asset URLs",
        ));
    }
    let evidence = verify_install_release(dist, manifest_path, manifest, Some(trust))?;
    if !evidence.signature_checked || !evidence.provenance_verified || !evidence.is_complete(true) {
        return Err(AppError::validation(format!(
            "release evidence is not acceptable: missing={}, mismatches={}, provenance_verified={}, signature_checked={}",
            evidence.missing(), evidence.mismatches(), evidence.provenance_verified, evidence.signature_checked
        )));
    }
    Ok(evidence)
}

/// Numeric version comparison (semver precedence, no ranges). Kept here so
/// `xtask` and `kelson self-update` share one answer to "is there an update".
pub fn compare_versions(a: &str, b: &str) -> Result<std::cmp::Ordering, AppError> {
    use std::cmp::Ordering;
    fn parts(v: &str) -> Result<(Vec<u64>, Option<Vec<String>>), AppError> {
        let core = v.split('+').next().unwrap_or(v);
        let (core, pre) = match core.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (core, None),
        };
        let numeric = core
            .split('.')
            .map(|n| {
                n.parse::<u64>().map_err(|_| {
                    AppError::validation(format!("version {v:?} is not numeric semver"))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if numeric.len() != 3 {
            return Err(AppError::validation(format!(
                "version {v:?} must be MAJOR.MINOR.PATCH"
            )));
        }
        Ok((
            numeric,
            pre.map(|p| p.split('.').map(str::to_string).collect()),
        ))
    }
    let (ac, ap) = parts(a)?;
    let (bc, bp) = parts(b)?;
    for (x, y) in ac.iter().zip(bc.iter()) {
        match x.cmp(y) {
            Ordering::Equal => {}
            other => return Ok(other),
        }
    }
    match (ap, bp) {
        (None, None) => Ok(Ordering::Equal),
        (None, Some(_)) => Ok(Ordering::Greater),
        (Some(_), None) => Ok(Ordering::Less),
        (Some(ap), Some(bp)) => {
            for (x, y) in ap.iter().zip(bp.iter()) {
                let xn = x.parse::<u64>();
                let yn = y.parse::<u64>();
                let ord = match (xn, yn) {
                    (Ok(xn), Ok(yn)) => xn.cmp(&yn),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => x.cmp(y),
                };
                if ord != Ordering::Equal {
                    return Ok(ord);
                }
            }
            Ok(ap.len().cmp(&bp.len()))
        }
    }
}

pub fn is_newer(current: &str, candidate: &str) -> Result<bool, AppError> {
    Ok(compare_versions(current, candidate)? == std::cmp::Ordering::Less)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kelson-install-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn populated_dist(version: &str) -> PathBuf {
        let dir = scratch("dist");
        for t in SUPPORTED_TARGETS {
            std::fs::write(
                dir.join(asset_file_name(version, t.triple, t.kind)),
                format!("bytes for {}", t.triple),
            )
            .unwrap();
        }
        dir
    }

    fn inputs(version: &str) -> ManifestInputs {
        ManifestInputs {
            version: version.into(),
            tag: format!("kelson/platform-v{version}"),
            channel: "stable".into(),
            base_url: "https://example.test/releases/download/kelson%2Fplatform-v0.1.0".into(),
            features: vec!["ai".into(), "mysql".into(), "postgres".into()],
            capabilities: BTreeMap::from([(
                "wasm-component-model".to_string(),
                vec!["wasmtime".to_string()],
            )]),
            external_budget: Some(ExternalBudget {
                used: 25,
                budget: 26,
            }),
            sbom: None,
        }
    }

    #[test]
    fn generation_hashes_every_supported_archive() {
        let dist = populated_dist("0.1.0");
        let manifest = generate_install_manifest(&dist, &inputs("0.1.0")).unwrap();
        assert_eq!(manifest.schema, INSTALL_MANIFEST_SCHEMA);
        assert_eq!(manifest.assets.len(), SUPPORTED_TARGETS.len());
        assert_eq!(
            manifest.assets[0].size,
            "bytes for x86_64-unknown-linux-gnu".len() as u64
        );
        assert_eq!(
            manifest.assets[0].sha256,
            sha256_hex(b"bytes for x86_64-unknown-linux-gnu")
        );
        assert!(manifest.assets[0]
            .url
            .ends_with("/kelson-0.1.0-x86_64-unknown-linux-gnu.tar.gz"));
        assert_eq!(
            manifest.asset_for("x86_64-pc-windows-msvc").unwrap().binary,
            "kelson.exe"
        );
        std::fs::remove_dir_all(&dist).unwrap();
    }

    #[test]
    fn a_missing_or_empty_archive_is_fatal() {
        let dist = populated_dist("0.1.0");
        let missing = dist.join(asset_file_name(
            "0.1.0",
            "aarch64-apple-darwin",
            ArchiveKind::TarGz,
        ));
        std::fs::remove_file(&missing).unwrap();
        let err = generate_install_manifest(&dist, &inputs("0.1.0")).unwrap_err();
        assert!(err.to_string().contains("missing"), "{err}");
        std::fs::write(&missing, b"").unwrap();
        let err = generate_install_manifest(&dist, &inputs("0.1.0")).unwrap_err();
        assert!(err.to_string().contains("empty"), "{err}");
        std::fs::remove_dir_all(&dist).unwrap();
    }

    #[test]
    fn an_archive_outside_the_supported_matrix_is_fatal() {
        let dist = populated_dist("0.1.0");
        std::fs::write(
            dist.join("kelson-0.1.0-riscv64gc-unknown-linux-gnu.tar.gz"),
            b"uninstallable",
        )
        .unwrap();
        let err = generate_install_manifest(&dist, &inputs("0.1.0")).unwrap_err();
        assert!(
            err.to_string()
                .contains("not an archive of a supported target"),
            "{err}"
        );
        std::fs::remove_dir_all(&dist).unwrap();
    }

    #[test]
    fn every_asset_is_one_line_and_round_trips() {
        let dist = populated_dist("0.1.0");
        let manifest = generate_install_manifest(&dist, &inputs("0.1.0")).unwrap();
        let path = dist.join(INSTALL_MANIFEST_FILE);
        write_install_manifest(&path, &manifest).unwrap();
        let raw = std::fs::read_to_string(&path).unwrap();

        let asset_lines: Vec<&str> = raw
            .lines()
            .filter(|l| l.trim_start().starts_with("{\"target\""))
            .collect();
        assert_eq!(asset_lines.len(), SUPPORTED_TARGETS.len());
        for line in &asset_lines {
            assert!(
                line.ends_with(',') || line.ends_with('}'),
                "one object per line"
            );
            let stripped = line.trim().trim_end_matches(',');
            let asset: InstallAsset = serde_json::from_str(stripped).unwrap();
            assert!(SUPPORTED_TARGETS.iter().any(|t| t.triple == asset.target));
        }

        let parsed = parse_install_manifest(&raw).unwrap();
        assert_eq!(parsed, manifest);
        let version_line = raw
            .lines()
            .find(|l| l.starts_with("  \"version\":"))
            .unwrap();
        assert_eq!(
            version_line.trim().trim_end_matches(','),
            "\"version\": \"0.1.0\""
        );
        std::fs::remove_dir_all(&dist).unwrap();
    }

    #[test]
    fn a_future_schema_is_refused_not_guessed() {
        let raw = r#"{"schema":2,"version":"1.0.0","tag":"t","channel":"stable","assets":[]}"#;
        let err = parse_install_manifest(raw).unwrap_err();
        assert!(err.to_string().contains("schema 2"), "{err}");
    }

    #[test]
    fn parsing_rejects_incomplete_or_rebound_asset_matrices() {
        let dist = populated_dist("0.1.0");
        let mut manifest = generate_install_manifest(&dist, &inputs("0.1.0")).unwrap();
        manifest.assets.pop();
        let err = manifest.validate().unwrap_err();
        assert!(err.to_string().contains("matrix is incomplete"), "{err}");

        let mut manifest = generate_install_manifest(&dist, &inputs("0.1.0")).unwrap();
        manifest.assets[0].url = "https://mirror.example/another-file.tar.gz".into();
        let err = manifest.validate().unwrap_err();
        assert!(err.to_string().contains("URL identity mismatch"), "{err}");
        std::fs::remove_dir_all(&dist).unwrap();
    }

    #[test]
    fn parser_rejects_unknown_fields_and_invalid_signed_payload_shape() {
        let dist = populated_dist("0.1.0");
        let manifest = generate_install_manifest(&dist, &inputs("0.1.0")).unwrap();
        let mut value = serde_json::to_value(&manifest).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .insert("unsigned_override".into(), serde_json::json!(true));
        let raw = serde_json::to_string(&value).unwrap();
        let err = parse_install_manifest(&raw).unwrap_err();
        assert!(err.to_string().contains("unknown field"), "{err}");

        let mut value = serde_json::to_value(&manifest).unwrap();
        value["assets"].as_array_mut().unwrap().pop();
        let raw = serde_json::to_string(&value).unwrap();
        let err = parse_install_manifest(&raw).unwrap_err();
        assert!(err.to_string().contains("matrix is incomplete"), "{err}");
        std::fs::remove_dir_all(&dist).unwrap();
    }

    #[test]
    fn manifest_validation_rejects_budget_and_capability_drift() {
        let dist = populated_dist("0.1.0");
        let mut manifest = generate_install_manifest(&dist, &inputs("0.1.0")).unwrap();
        manifest.external_budget = Some(ExternalBudget {
            used: 27,
            budget: 26,
        });
        assert!(manifest
            .validate()
            .unwrap_err()
            .to_string()
            .contains("budget"));

        let mut manifest = generate_install_manifest(&dist, &inputs("0.1.0")).unwrap();
        manifest.assets[0]
            .capabilities
            .push("unreviewed-capability".into());
        assert!(manifest
            .validate()
            .unwrap_err()
            .to_string()
            .contains("differs from manifest features"));

        let mut manifest = generate_install_manifest(&dist, &inputs("0.1.0")).unwrap();
        manifest.sbom = Some(EvidenceRef {
            file: asset_file_name(
                &manifest.version,
                &manifest.assets[0].target,
                manifest.assets[0].kind,
            ),
            sha256: "a".repeat(64),
        });
        assert!(manifest
            .validate()
            .unwrap_err()
            .to_string()
            .contains("duplicate release evidence filename"));
        std::fs::remove_dir_all(&dist).unwrap();
    }

    #[test]
    fn version_precedence_follows_semver() {
        use std::cmp::Ordering::*;
        assert_eq!(compare_versions("0.1.0", "0.2.0").unwrap(), Less);
        assert_eq!(compare_versions("0.10.0", "0.9.9").unwrap(), Greater);
        assert_eq!(compare_versions("1.0.0", "1.0.0").unwrap(), Equal);
        assert_eq!(compare_versions("1.0.0-alpha", "1.0.0").unwrap(), Less);
        assert_eq!(
            compare_versions("1.0.0-alpha.2", "1.0.0-alpha.10").unwrap(),
            Less
        );
        assert_eq!(compare_versions("1.0.0-alpha", "1.0.0-beta").unwrap(), Less);
        assert_eq!(compare_versions("1.0.0+build.9", "1.0.0").unwrap(), Equal);
        assert!(is_newer("0.1.0", "0.2.0").unwrap());
        assert!(!is_newer("0.2.0", "0.1.0").unwrap());
        assert!(compare_versions("1.0", "1.0.0").is_err());
        assert!(compare_versions("v1.0.0", "1.0.0").is_err());
    }

    #[test]
    fn unsupported_release_identifiers_never_reach_a_url() {
        let dist = populated_dist("0.1.0");
        let mut bad = inputs("0.1.0");
        bad.version = "../0.1.0".into();
        let err = generate_install_manifest(&dist, &bad).unwrap_err();
        assert!(err.to_string().contains("release identifier"), "{err}");
        std::fs::remove_dir_all(&dist).unwrap();
    }

    #[test]
    fn the_sbom_digest_is_derived_from_the_shipped_bytes() {
        let dist = populated_dist("0.1.0");
        std::fs::write(dist.join("kelson-0.1.0.cdx.json"), b"{\"bom\":true}").unwrap();
        let mut with_evidence = inputs("0.1.0");
        with_evidence.sbom = Some("kelson-0.1.0.cdx.json".into());
        let manifest = generate_install_manifest(&dist, &with_evidence).unwrap();
        let sbom = manifest.sbom.clone().expect("the manifest names the sbom");
        assert_eq!(sbom.file, "kelson-0.1.0.cdx.json");
        assert_eq!(sbom.sha256, sha256_hex(b"{\"bom\":true}"));

        let path = dist.join(INSTALL_MANIFEST_FILE);
        write_install_manifest(&path, &manifest).unwrap();
        let raw = std::fs::read_to_string(&path).unwrap();
        let line = raw
            .lines()
            .find(|l| l.starts_with("  \"sbom\":"))
            .expect("the manifest carries one sbom line");
        assert!(
            line.contains("\"file\": \"kelson-0.1.0.cdx.json\""),
            "{line}"
        );
        assert!(
            line.contains(&format!("\"sha256\": \"{}\"", sbom.sha256)),
            "{line}"
        );
        assert_eq!(parse_install_manifest(&raw).unwrap(), manifest);
        std::fs::remove_dir_all(&dist).unwrap();
    }

    #[test]
    fn evidence_that_is_missing_or_outside_the_release_root_is_fatal() {
        let dist = populated_dist("0.1.0");
        let mut missing = inputs("0.1.0");
        missing.sbom = Some("kelson-0.1.0.cdx.json".into());
        let err = generate_install_manifest(&dist, &missing).unwrap_err();
        assert!(err.to_string().contains("missing or unreadable"), "{err}");

        std::fs::write(dist.join("kelson-0.1.0.cdx.json"), b"{}").unwrap();
        for escape in ["../sbom.json", "sub/sbom.json", ".hidden.json"] {
            let mut bad = inputs("0.1.0");
            bad.sbom = Some(escape.into());
            let err = generate_install_manifest(&dist, &bad).unwrap_err();
            assert!(
                err.to_string().contains("plain file name"),
                "{escape}: {err}"
            );
        }
        std::fs::remove_dir_all(&dist).unwrap();
    }

    #[test]
    fn a_manifest_written_before_evidence_existed_still_parses() {
        let dist = populated_dist("0.1.0");
        let manifest = generate_install_manifest(&dist, &inputs("0.1.0")).unwrap();
        assert!(manifest.sbom.is_none());
        // Older manifests simply have no field; serde's default must accept it.
        let raw = serde_json::to_string(&manifest).unwrap();
        let parsed = parse_install_manifest(&raw).unwrap();
        assert!(parsed.sbom.is_none());
        std::fs::remove_dir_all(&dist).unwrap();
    }

    // ----------------------------------------------------- release evidence

    fn subject_line(name: &str, sha256: &str) -> String {
        serde_json::json!({
            "name": name,
            "digest": { "sha256": sha256 }
        })
        .to_string()
    }

    /// A complete release: the archives, the SBOM the manifest names, the
    /// manifest itself and a provenance statement naming all three.
    struct Release {
        dir: PathBuf,
        dist: PathBuf,
        manifest_path: PathBuf,
        manifest: InstallManifest,
    }

    impl Release {
        fn build(version: &str) -> Release {
            let dir = scratch("evidence");
            let dist = dir.join("dist");
            std::fs::create_dir_all(&dist).unwrap();
            for target in SUPPORTED_TARGETS {
                std::fs::write(
                    dist.join(asset_file_name(version, target.triple, target.kind)),
                    format!("archive bytes for {}", target.triple),
                )
                .unwrap();
            }
            let sbom_name = format!("kelson-{version}.cdx.json");
            std::fs::write(dist.join(&sbom_name), b"{\"bomFormat\":\"CycloneDX\"}").unwrap();
            let mut release_inputs = inputs(version);
            release_inputs.sbom = Some(sbom_name.clone());
            let manifest = generate_install_manifest(&dist, &release_inputs).unwrap();
            let manifest_path = dist.join(INSTALL_MANIFEST_FILE);
            write_install_manifest(&manifest_path, &manifest).unwrap();
            let release = Release {
                dir,
                dist,
                manifest_path,
                manifest,
            };
            release.write_statement(&release.subject_lines());
            release
        }

        /// The exact subject lines a statement must carry to attest this
        /// release, built from the release's own bytes.
        fn subject_lines(&self) -> Vec<String> {
            let mut lines = vec![subject_line(
                INSTALL_MANIFEST_FILE,
                &sha256_hex(&std::fs::read(&self.manifest_path).unwrap()),
            )];
            if let Some(sbom) = &self.manifest.sbom {
                lines.push(subject_line(&sbom.file, &sbom.sha256));
            }
            for asset in &self.manifest.assets {
                lines.push(subject_line(
                    &asset_file_name(&self.manifest.version, &asset.target, asset.kind),
                    &asset.sha256,
                ));
            }
            lines
        }

        fn write_statement(&self, subjects: &[String]) {
            let subject_values: Vec<serde_json::Value> = subjects
                .iter()
                .map(|raw| serde_json::from_str(raw).unwrap())
                .collect();
            let manifest_sha = sha256_hex(&std::fs::read(&self.manifest_path).unwrap());
            let sbom = self.manifest.sbom.as_ref().unwrap();
            let statement = serde_json::json!({
                "_type": "https://in-toto.io/Statement/v1",
                "subject": subject_values,
                "predicateType": "https://slsa.dev/provenance/v1",
                "predicate": {
                    "buildDefinition": {
                        "buildType": "https://kelson.dev/buildtypes/fused-release/v1",
                        "externalParameters": {
                            "version": self.manifest.version,
                            "tag": self.manifest.tag,
                            "channel": self.manifest.channel,
                            "features": self.manifest.features,
                            "capabilities": self.manifest.capabilities,
                        },
                        "internalParameters": {
                            "installManifest": {
                                "file": INSTALL_MANIFEST_FILE,
                                "sha256": manifest_sha,
                            },
                            "sbom": {
                                "file": sbom.file,
                                "sha256": sbom.sha256,
                            },
                        },
                        "resolvedDependencies": [
                            {
                                "name": INSTALL_MANIFEST_FILE,
                                "uri": format!("file:{INSTALL_MANIFEST_FILE}"),
                                "digest": {"sha256": manifest_sha},
                            },
                            {
                                "name": sbom.file,
                                "uri": format!("file:{}", sbom.file),
                                "digest": {"sha256": sbom.sha256},
                            },
                        ],
                    },
                    "runDetails": {
                        "builder": {"id": "https://builder.example/test"},
                        "metadata": {
                            "invocationId": "fixture-1",
                            "startedOn": "2026-01-01T00:00:00Z",
                            "finishedOn": "2026-01-01T00:00:01Z",
                        },
                        "byproducts": [],
                    },
                },
            });
            std::fs::write(
                self.dist
                    .join(format!("kelson-{}.intoto.json", self.manifest.version)),
                serde_json::to_vec_pretty(&statement).unwrap(),
            )
            .unwrap();
        }

        fn verify(&self, _require_provenance: bool, trust: Option<&TrustRoot>) -> ReleaseEvidence {
            verify_install_release(&self.dist, &self.manifest_path, &self.manifest, trust).unwrap()
        }
    }

    impl Drop for Release {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn nested_duplicate_slsa_object_members_are_rejected() {
        let release = Release::build("0.1.0");
        let path = release
            .dist
            .join(format!("kelson-{}.intoto.json", release.manifest.version));
        let raw = std::fs::read_to_string(&path).unwrap();
        let marker = "\"buildType\": \"https://kelson.dev/buildtypes/fused-release/v1\"";
        assert!(raw.contains(marker), "fixture marker must exist");
        let duplicated = raw.replacen(marker, &format!("{marker}, {marker}"), 1);
        std::fs::write(&path, duplicated).unwrap();
        let evidence = release.verify(true, None);
        assert!(!evidence.provenance_verified);
        let provenance = evidence
            .subjects
            .iter()
            .find(|subject| subject.kind == SubjectKind::Provenance)
            .unwrap();
        assert!(matches!(provenance.status, EvidenceStatus::Mismatch { .. }));
    }

    #[test]
    fn a_complete_release_verifies_every_subject_of_the_chain() {
        let release = Release::build("0.1.0");
        let evidence = release.verify(true, None);
        assert_eq!(evidence.mismatches(), 0);
        assert_eq!(evidence.missing(), 0);
        assert!(evidence.provenance_verified);
        assert!(evidence.is_complete(true));
        assert!(evidence
            .subjects
            .iter()
            .all(|subject| subject.status == EvidenceStatus::Verified));
        assert_eq!(
            evidence
                .subjects
                .iter()
                .filter(|s| s.kind == SubjectKind::Archive)
                .count(),
            SUPPORTED_TARGETS.len()
        );
    }

    #[test]
    fn a_tampered_archive_is_a_mismatch_and_never_a_pass() {
        let release = Release::build("0.1.0");
        let target = SUPPORTED_TARGETS[0];
        let archive = release
            .dist
            .join(asset_file_name("0.1.0", target.triple, target.kind));
        std::fs::write(&archive, b"tampered archive bytes!!").unwrap();
        let evidence = release.verify(true, None);
        assert_eq!(evidence.mismatches(), 1);
        assert!(!evidence.is_complete(true));
        let verdict = evidence
            .subjects
            .iter()
            .find(|s| s.kind == SubjectKind::Archive)
            .unwrap();
        assert!(matches!(verdict.status, EvidenceStatus::Mismatch { .. }));
    }

    #[test]
    fn a_statement_that_does_not_name_an_archive_is_a_mismatch() {
        let release = Release::build("0.1.0");
        let mut lines = release.subject_lines();
        lines.pop();
        release.write_statement(&lines);
        let evidence = release.verify(true, None);
        assert!(!evidence.provenance_verified);
        assert_eq!(evidence.mismatches(), 1);
        assert!(!evidence.is_complete(true));
    }

    #[test]
    fn a_missing_statement_is_missing_and_only_fatal_when_required() {
        let release = Release::build("0.1.0");
        std::fs::remove_file(
            release
                .dist
                .join(format!("kelson-{}.intoto.json", release.manifest.version)),
        )
        .unwrap();
        let evidence = release.verify(false, None);
        assert!(!evidence.provenance_verified);
        assert_eq!(evidence.missing(), 1);
        assert!(
            evidence.is_complete(false),
            "a release without a statement is still installable by default"
        );
        assert!(
            !evidence.is_complete(true),
            "a deploy that demands provenance refuses a release without one"
        );
    }

    #[test]
    fn a_missing_sbom_is_missing_even_when_provenance_is_not_required() {
        let release = Release::build("0.1.0");
        std::fs::remove_file(release.dist.join("kelson-0.1.0.cdx.json")).unwrap();
        let evidence = release.verify(false, None);
        assert_eq!(evidence.missing(), 1);
        assert!(
            !evidence.is_complete(false),
            "the manifest declares the SBOM, so its absence is fatal"
        );
    }

    #[test]
    fn a_signed_statement_verifies_and_unsigned_or_forged_ones_are_refused() {
        use eghil_integrity::signature::{signature_path, SigningKey};

        let release = Release::build("0.1.0");
        let signing = SigningKey::from_seed(&[13u8; 32]).unwrap();
        let trust = TrustRoot::from_toml(&format!(
            "[policy]\nmode = \"enforce\"\n[roles]\nrelease = [\"release-test\"]\n[[key]]\nid = \"release-test\"\npublic_key = \"{}\"\n",
            signing.public_key_hex()
        ))
        .unwrap();
        let statement = release
            .dist
            .join(format!("kelson-{}.intoto.json", release.manifest.version));

        // No trust root: the digest chain is unchanged and says so.
        let digest_only = release.verify(true, None);
        assert!(digest_only.provenance_verified);
        assert!(!digest_only.signature_checked);

        // A trust root demands a signature; an unsigned statement fails.
        let unsigned = release.verify(true, Some(&trust));
        assert!(unsigned.signature_checked);
        assert!(!unsigned.provenance_verified);
        assert!(!unsigned.is_complete(true));
        let provenance = unsigned
            .subjects
            .iter()
            .find(|subject| subject.kind == SubjectKind::Provenance)
            .unwrap();
        assert!(matches!(provenance.status, EvidenceStatus::Mismatch { .. }));
        let unsigned_manifest = unsigned
            .subjects
            .iter()
            .find(|subject| subject.kind == SubjectKind::Manifest)
            .unwrap();
        assert!(matches!(unsigned_manifest.status, EvidenceStatus::Missing));

        // Sign the exact installer manifest and statement bytes: both are
        // independently covered by the pinned release identity.
        let manifest_bytes = std::fs::read(&release.manifest_path).unwrap();
        std::fs::write(
            signature_path(&release.manifest_path),
            signing
                .sign("release-test", &manifest_bytes)
                .to_json_pretty(),
        )
        .unwrap();
        let bytes = std::fs::read(&statement).unwrap();
        std::fs::write(
            signature_path(&statement),
            signing.sign("release-test", &bytes).to_json_pretty(),
        )
        .unwrap();
        let signed = release.verify(true, Some(&trust));
        assert!(signed.provenance_verified, "{signed:?}");
        assert!(signed.is_complete(true));

        // A rewritten installer manifest invalidates its detached signature
        // even if the archives and provenance statement are left untouched.
        let mut tampered_manifest = manifest_bytes.clone();
        tampered_manifest.extend_from_slice(b"\n ");
        std::fs::write(&release.manifest_path, &tampered_manifest).unwrap();
        let manifest_tamper = release.verify(true, Some(&trust));
        let manifest_verdict = manifest_tamper
            .subjects
            .iter()
            .find(|subject| subject.kind == SubjectKind::Manifest)
            .unwrap();
        assert!(matches!(
            manifest_verdict.status,
            EvidenceStatus::Mismatch { .. }
        ));
        std::fs::write(&release.manifest_path, &manifest_bytes).unwrap();

        // A signature from a key outside the root is refused.
        let stranger = SigningKey::from_seed(&[14u8; 32]).unwrap();
        std::fs::write(
            signature_path(&statement),
            stranger.sign("release-test", &bytes).to_json_pretty(),
        )
        .unwrap();
        assert!(!release.verify(true, Some(&trust)).provenance_verified);

        // Tampered statement bytes break the signature even when the
        // subjects inside still pass the textual checks.
        let mut tampered = bytes.clone();
        tampered.push(b' ');
        std::fs::write(&statement, &tampered).unwrap();
        std::fs::write(
            signature_path(&statement),
            signing.sign("release-test", &bytes).to_json_pretty(),
        )
        .unwrap();
        assert!(!release.verify(true, Some(&trust)).provenance_verified);
    }
}
