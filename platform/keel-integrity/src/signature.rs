//! Signed attestations (ADR 0034 / D-99): Ed25519 envelopes, the pinned
//! trust root, and the module-attestation rule.
//!
//! A statement is a JSON document; its signature is a detached JSON envelope
//! `<statement>.sig` over the byte-exact statement. The trust root
//! (`trust/release-signing.toml`) is the enforcement switch: with no trust
//! root, entries without an attestation load as before and an entry that
//! *declares* one is refused (an unverifiable attestation is refused, never
//! ignored).
//!
//! Every refusal carries a named `KSN_ATTESTATION_*` code — boot-style, no
//! HTTP status — the same spirit as `WasmError::Grant`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Workspace-relative trust root path (the enforcement switch).
pub const TRUST_ROOT_FILE: &str = "trust/release-signing.toml";
/// The in-toto statement type every attestation carries.
pub const STATEMENT_TYPE: &str = "https://in-toto.io/Statement/v1";
/// The module attestation predicate type.
pub const MODULE_PREDICATE_TYPE: &str = "https://kelson.dev/attestation/module/v1";
/// The only signature algorithm v1 accepts.
pub const ENVELOPE_ALG: &str = "ed25519";

pub const NO_TRUST_ROOT: &str = "KSN_ATTESTATION_NO_TRUST_ROOT";
pub const MISSING: &str = "KSN_ATTESTATION_MISSING";
pub const MALFORMED: &str = "KSN_ATTESTATION_MALFORMED";
pub const UNTRUSTED_KEY: &str = "KSN_ATTESTATION_UNTRUSTED_KEY";
pub const BAD_SIGNATURE: &str = "KSN_ATTESTATION_BAD_SIGNATURE";
pub const SUBJECT_MISMATCH: &str = "KSN_ATTESTATION_SUBJECT_MISMATCH";
pub const MANIFEST_MISMATCH: &str = "KSN_ATTESTATION_MANIFEST_MISMATCH";
pub const CAPABILITY_MISMATCH: &str = "KSN_ATTESTATION_CAPABILITY_MISMATCH";
pub const SBOM_MISMATCH: &str = "KSN_ATTESTATION_SBOM_MISMATCH";
pub const REVOKED_KEY: &str = "KSN_ATTESTATION_REVOKED_KEY";
pub const REPLAY_REJECTED: &str = "KSN_ATTESTATION_REPLAY_REJECTED";
pub const POLICY_VIOLATION: &str = "KSN_ATTESTATION_POLICY_VIOLATION";

/// Explicit trust enforcement mode (`MNC-P9a-2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrustPolicyMode {
    #[default]
    Enforce,
    RecordOnly,
}

/// Trusted publisher entry in `trust/release-signing.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustedPublisher {
    pub id: String,
    pub key_ids: Vec<String>,
}

/// A refusal with a stable code (`KSN_ATTESTATION_*`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttestationError {
    pub code: &'static str,
    pub message: String,
}

impl AttestationError {
    pub fn new(code: &'static str, message: impl Into<String>) -> AttestationError {
        AttestationError {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for AttestationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for AttestationError {}

fn malformed(message: impl Into<String>) -> AttestationError {
    AttestationError::new(MALFORMED, message)
}

// ------------------------------------------------------------------ trust root

/// One reviewed public key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustedKey {
    pub id: String,
    /// 32-byte Ed25519 public key, hex.
    pub public_key: String,
}

impl TrustedKey {
    fn bytes(&self) -> Result<[u8; 32], AttestationError> {
        let bytes = hex_decode(&self.public_key).ok_or_else(|| {
            malformed(format!(
                "trust root key {:?}: public_key is not hex",
                self.id
            ))
        })?;
        let len = bytes.len();
        bytes.try_into().map_err(|_| {
            malformed(format!(
                "trust root key {:?}: public_key must be 32 bytes (64 hex chars), got {len}",
                self.id
            ))
        })
    }
}

/// The reviewed key set an attestation must verify against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustRoot {
    keys: Vec<TrustedKey>,
    policy_mode: TrustPolicyMode,
    min_version: Option<String>,
    revoked_keys: Vec<String>,
    /// Monotonic trust-root generation used to reject rollback during live reload.
    epoch: u64,
    publishers: Vec<TrustedPublisher>,
    roles: BTreeMap<String, Vec<String>>,
}

impl Default for TrustRoot {
    fn default() -> Self {
        Self {
            keys: Vec::new(),
            policy_mode: TrustPolicyMode::Enforce,
            min_version: None,
            revoked_keys: Vec::new(),
            epoch: 1,
            publishers: Vec::new(),
            roles: BTreeMap::new(),
        }
    }
}

impl TrustRoot {
    /// Parse `[[key]] id / public_key` plus optional `[policy]`, `[roles]`, and `[[publisher]]`.
    pub fn from_toml(raw: &str) -> Result<TrustRoot, AttestationError> {
        let doc: toml::Value = raw
            .parse()
            .map_err(|e| malformed(format!("trust root: invalid TOML: {e}")))?;
        let table = doc
            .as_table()
            .ok_or_else(|| malformed("trust root: the document is not a table"))?;
        for name in table.keys() {
            if !matches!(name.as_str(), "key" | "policy" | "roles" | "publisher") {
                return Err(malformed(format!(
                    "trust root: unknown table {name:?} (accepted: [[key]], [policy], [roles], [[publisher]])"
                )));
            }
        }
        let mut policy_mode = TrustPolicyMode::Enforce;
        let mut min_version = None;
        let mut revoked_keys = Vec::new();
        let mut epoch = 1_u64;
        if let Some(policy) = table.get("policy").and_then(toml::Value::as_table) {
            if let Some(mode_str) = policy.get("mode").and_then(toml::Value::as_str) {
                policy_mode = match mode_str {
                    "enforce" => TrustPolicyMode::Enforce,
                    "record-only" => TrustPolicyMode::RecordOnly,
                    other => {
                        return Err(malformed(format!(
                            "trust root: [policy] unknown mode {other:?} (expected \"enforce\" or \"record-only\")"
                        )))
                    }
                };
            }
            if let Some(mv) = policy.get("min_version").and_then(toml::Value::as_str) {
                min_version = Some(mv.to_string());
            }
            if let Some(value) = policy.get("epoch") {
                epoch = value
                    .as_integer()
                    .and_then(|value| u64::try_from(value).ok())
                    .filter(|value| *value > 0)
                    .ok_or_else(|| {
                        malformed("trust root: [policy].epoch must be a positive integer")
                    })?;
            }
            if let Some(revoked) = policy.get("revoked_keys").and_then(toml::Value::as_array) {
                for item in revoked {
                    if let Some(k) = item.as_str() {
                        revoked_keys.push(k.to_string());
                    }
                }
            }
        }
        let mut publishers = Vec::new();
        if let Some(pub_arr) = table.get("publisher").and_then(toml::Value::as_array) {
            for entry in pub_arr {
                let Some(tbl) = entry.as_table() else {
                    continue;
                };
                let id = tbl
                    .get("id")
                    .and_then(toml::Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let key_ids = tbl
                    .get("key_ids")
                    .and_then(toml::Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(toml::Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                if !id.is_empty() {
                    publishers.push(TrustedPublisher { id, key_ids });
                }
            }
        }
        let entries = table
            .get("key")
            .and_then(toml::Value::as_array)
            .ok_or_else(|| malformed("trust root: no [[key]] entries"))?;
        if entries.is_empty() {
            return Err(malformed("trust root: no [[key]] entries"));
        }
        let mut keys: Vec<TrustedKey> = Vec::with_capacity(entries.len());
        for (idx, entry) in entries.iter().enumerate() {
            let entry = entry.as_table().ok_or_else(|| {
                malformed(format!("trust root: [[key]] entry {idx} is not a table"))
            })?;
            for name in entry.keys() {
                if name != "id" && name != "public_key" {
                    return Err(malformed(format!(
                        "trust root: [[key]] entry {idx}: unknown field {name:?}"
                    )));
                }
            }
            let id = entry
                .get("id")
                .and_then(toml::Value::as_str)
                .filter(|id| !id.is_empty())
                .ok_or_else(|| {
                    malformed(format!(
                        "trust root: [[key]] entry {idx}: missing non-empty `id`"
                    ))
                })?;
            let public_key = entry
                .get("public_key")
                .and_then(toml::Value::as_str)
                .ok_or_else(|| {
                    malformed(format!("trust root: [[key]] {id:?}: missing `public_key`"))
                })?;
            let key = TrustedKey {
                id: id.to_string(),
                public_key: public_key.to_string(),
            };
            key.bytes()?;
            if keys.iter().any(|existing| existing.id == key.id) {
                return Err(malformed(format!(
                    "trust root: duplicate key id {:?}",
                    key.id
                )));
            }
            keys.push(key);
        }
        let mut roles = BTreeMap::new();
        if let Some(role_table) = table.get("roles").and_then(toml::Value::as_table) {
            for (role, value) in role_table {
                if role.trim().is_empty() {
                    return Err(malformed("trust root: role name must not be empty"));
                }
                let values = value.as_array().ok_or_else(|| {
                    malformed(format!(
                        "trust root: role {role:?} must be an array of key ids"
                    ))
                })?;
                let mut key_ids = Vec::new();
                for item in values {
                    let key_id = item
                        .as_str()
                        .filter(|id| !id.trim().is_empty())
                        .ok_or_else(|| {
                            malformed(format!(
                                "trust root: role {role:?} contains an empty/non-string key id"
                            ))
                        })?;
                    if !keys.iter().any(|key| key.id == key_id) {
                        return Err(malformed(format!(
                            "trust root: role {role:?} references unknown key {key_id:?}"
                        )));
                    }
                    if key_ids.iter().any(|existing| existing == key_id) {
                        return Err(malformed(format!(
                            "trust root: role {role:?} contains duplicate key {key_id:?}"
                        )));
                    }
                    key_ids.push(key_id.to_string());
                }
                if key_ids.is_empty() {
                    return Err(malformed(format!(
                        "trust root: role {role:?} must contain at least one key"
                    )));
                }
                roles.insert(role.to_string(), key_ids);
            }
        }

        Ok(TrustRoot {
            keys,
            policy_mode,
            min_version,
            revoked_keys,
            epoch,
            publishers,
            roles,
        })
    }

    /// Read `<root>/trust/release-signing.toml` explicitly (`MNC-P9a-2`):
    /// a missing trust root is refused (`NO_TRUST_ROOT`) rather than silently skipped.
    pub fn load_workspace_explicit(root: &Path) -> Result<TrustRoot, AttestationError> {
        let path = root.join(TRUST_ROOT_FILE);
        if !path.exists() {
            return Err(AttestationError::new(
                NO_TRUST_ROOT,
                format!(
                    "trust root missing at {} (policy mode cannot be silently bypassed)",
                    path.display()
                ),
            ));
        }
        Self::load(&path)
    }

    pub fn policy_mode(&self) -> TrustPolicyMode {
        self.policy_mode
    }

    /// Monotonic generation of this trust-root document. Missing values are
    /// treated as generation 1 for backward compatibility; production trust
    /// roots should declare an explicit epoch.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Return true only when `next` is a safe, forward-only successor. Existing
    /// revoked IDs can never be un-revoked, active role keys may only disappear
    /// when explicitly listed as revoked, and an existing key ID cannot be
    /// rebound to different public key material.
    pub fn permits_successor(&self, next: &TrustRoot, role: &str) -> bool {
        if next.epoch <= self.epoch
            || next.policy_mode != TrustPolicyMode::Enforce
            || !next.has_usable_key_for_role(role)
        {
            return false;
        }
        if self.revoked_keys.iter().any(|id| !next.is_revoked(id)) {
            return false;
        }
        for old_key in &self.keys {
            if let Some(next_key) = next.key(&old_key.id) {
                if next_key.public_key != old_key.public_key {
                    return false;
                }
            }
        }
        if let Some(old_role_keys) = self.roles.get(role) {
            for id in old_role_keys {
                if !self.is_revoked(id)
                    && (!next.is_authorized_for_role(role, id) && !next.is_revoked(id))
                {
                    return false;
                }
            }
        }
        true
    }

    pub fn is_revoked(&self, key_id: &str) -> bool {
        self.revoked_keys.iter().any(|k| k == key_id)
    }

    pub fn publishers(&self) -> &[TrustedPublisher] {
        &self.publishers
    }

    /// Whether a pinned key is explicitly authorized for a trust-root role.
    /// An absent role is not an implicit authorization.
    pub fn has_role(&self, role: &str) -> bool {
        self.roles.get(role).is_some_and(|ids| !ids.is_empty())
    }

    /// Whether a role has at least one key that is both present in this trust
    /// root and not revoked. A non-empty role entry containing only unknown or
    /// revoked key IDs is not sufficient for fail-closed service startup.
    pub fn has_usable_key_for_role(&self, role: &str) -> bool {
        self.roles.get(role).is_some_and(|ids| {
            ids.iter()
                .any(|id| self.key(id).is_some() && !self.is_revoked(id))
        })
    }

    pub fn is_authorized_for_role(&self, role: &str, key_id: &str) -> bool {
        self.roles
            .get(role)
            .is_some_and(|ids| ids.iter().any(|id| id == key_id))
    }

    pub fn check_anti_replay(&self, version: &str) -> Result<(), AttestationError> {
        if let Some(min_v) = &self.min_version {
            if version < min_v.as_str() {
                return Err(AttestationError::new(
                    REPLAY_REJECTED,
                    format!(
                        "policy violation: module version {version:?} is below anti-replay floor {min_v:?}"
                    ),
                ));
            }
        }
        Ok(())
    }

    /// Read a trust root from an explicit path.
    pub fn load(path: &Path) -> Result<TrustRoot, AttestationError> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| malformed(format!("trust root {}: {e}", path.display())))?;
        TrustRoot::from_toml(&raw).map_err(|e| {
            AttestationError::new(e.code, format!("{}: {}", path.display(), e.message))
        })
    }

    /// Read `<root>/trust/release-signing.toml`.
    ///
    /// `Ok(None)` means no signing regime is declared (the v1-compatible
    /// path); a trust root that exists but does not parse is an error — a
    /// mistyped root must never silently disable enforcement.
    pub fn load_workspace(root: &Path) -> Result<Option<TrustRoot>, AttestationError> {
        let path = root.join(TRUST_ROOT_FILE);
        match std::fs::read_to_string(&path) {
            Ok(raw) => Ok(Some(TrustRoot::from_toml(&raw).map_err(|e| {
                AttestationError::new(e.code, format!("{}: {}", path.display(), e.message))
            })?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(malformed(format!("trust root {}: {e}", path.display()))),
        }
    }

    pub fn key(&self, id: &str) -> Option<&TrustedKey> {
        self.keys.iter().find(|key| key.id == id)
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

// -------------------------------------------------------------------- envelope

/// The detached signature file written beside a statement (`<statement>.sig`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignatureEnvelope {
    pub alg: String,
    pub key_id: String,
    /// 64-byte Ed25519 signature, hex.
    pub sig: String,
}

impl SignatureEnvelope {
    pub fn parse(raw: &str) -> Result<SignatureEnvelope, AttestationError> {
        serde_json::from_str(raw)
            .map_err(|e| malformed(format!("signature envelope: invalid JSON: {e}")))
    }

    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).expect("a signature envelope always serializes")
    }

    /// Verify the envelope over `message` against the trust root.
    pub fn verify(&self, trust: &TrustRoot, message: &[u8]) -> Result<(), AttestationError> {
        if self.alg != ENVELOPE_ALG {
            return Err(malformed(format!(
                "signature envelope: unsupported algorithm {:?} (only {ENVELOPE_ALG:?} is accepted)",
                self.alg
            )));
        }
        if trust.is_revoked(&self.key_id) {
            return Err(AttestationError::new(
                REVOKED_KEY,
                format!(
                    "publisher key {:?} has been revoked in trust/release-signing.toml",
                    self.key_id
                ),
            ));
        }
        let key = trust.key(&self.key_id).ok_or_else(|| {
            AttestationError::new(
                UNTRUSTED_KEY,
                format!(
                    "signature envelope: key id {:?} is not in the trust root ({} trusted key(s))",
                    self.key_id,
                    trust.len()
                ),
            )
        })?;
        let public_key = key.bytes()?;
        let signature = hex_decode(&self.sig)
            .ok_or_else(|| malformed("signature envelope: `sig` is not hex"))?;
        if signature.len() != 64 {
            return Err(malformed(format!(
                "signature envelope: `sig` must be 64 bytes (128 hex chars), got {}",
                signature.len()
            )));
        }
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, public_key)
            .verify(message, &signature)
            .map_err(|_| {
                AttestationError::new(
                    BAD_SIGNATURE,
                    format!(
                        "signature envelope: the signature does not verify against key {:?}",
                        self.key_id
                    ),
                )
            })
    }
}

/// Verify a detached envelope JSON over `message`.
pub fn verify_message(
    envelope_json: &str,
    message: &[u8],
    trust: &TrustRoot,
) -> Result<(), AttestationError> {
    SignatureEnvelope::parse(envelope_json)?.verify(trust, message)
}

/// The path a statement's detached signature lives at.
pub fn signature_path(statement: &Path) -> PathBuf {
    let mut os = statement.as_os_str().to_os_string();
    os.push(".sig");
    PathBuf::from(os)
}

// --------------------------------------------------------------------- signing

/// An Ed25519 signing key.
///
/// Release signing reads PKCS#8 DER (`cargo xtask provenance --sign-key`);
/// [`SigningKey::from_seed`] exists for fixtures and operator tooling that
/// already holds a seed. Key generation stays outside the tree (ADR 0034 §1).
pub struct SigningKey {
    pair: ring::signature::Ed25519KeyPair,
}

impl SigningKey {
    /// Accepts PKCS#8 v1 and v2: v1 (private key only) is what OpenSSL's
    /// `genpkey -algorithm ed25519` writes; `from_pkcs8` alone refuses it.
    pub fn from_pkcs8_der(der: &[u8]) -> Result<SigningKey, AttestationError> {
        ring::signature::Ed25519KeyPair::from_pkcs8_maybe_unchecked(der)
            .map(|pair| SigningKey { pair })
            .map_err(|e| malformed(format!("signing key: not a PKCS#8 Ed25519 document: {e}")))
    }

    pub fn from_seed(seed: &[u8]) -> Result<SigningKey, AttestationError> {
        ring::signature::Ed25519KeyPair::from_seed_unchecked(seed)
            .map(|pair| SigningKey { pair })
            .map_err(|e| malformed(format!("signing key: invalid Ed25519 seed: {e}")))
    }

    pub fn public_key_hex(&self) -> String {
        use ring::signature::KeyPair;
        hex_encode(self.pair.public_key().as_ref())
    }

    pub fn sign(&self, key_id: &str, message: &[u8]) -> SignatureEnvelope {
        SignatureEnvelope {
            alg: ENVELOPE_ALG.to_string(),
            key_id: key_id.to_string(),
            sig: hex_encode(self.pair.sign(message).as_ref()),
        }
    }
}

// ------------------------------------------------------------------- statement

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DigestSet {
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttestationSubject {
    pub name: String,
    pub digest: DigestSet,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleIdentity {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SbomRef {
    pub file: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModulePredicate {
    pub module: ModuleIdentity,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sbom: Option<SbomRef>,
}

/// The module attestation v1 statement (ADR 0034 §3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleAttestation {
    #[serde(rename = "_type")]
    pub statement_type: String,
    pub subject: Vec<AttestationSubject>,
    #[serde(rename = "predicateType")]
    pub predicate_type: String,
    pub predicate: ModulePredicate,
}

impl ModuleAttestation {
    /// Build the document an attested module ships.
    pub fn new(
        artifact_name: &str,
        artifact_sha256: &str,
        module_name: &str,
        module_version: &str,
        capabilities: &[String],
        sbom: Option<SbomRef>,
    ) -> ModuleAttestation {
        let mut capabilities = capabilities.to_vec();
        capabilities.sort();
        capabilities.dedup();
        ModuleAttestation {
            statement_type: STATEMENT_TYPE.to_string(),
            subject: vec![AttestationSubject {
                name: artifact_name.to_string(),
                digest: DigestSet {
                    sha256: artifact_sha256.to_string(),
                },
            }],
            predicate_type: MODULE_PREDICATE_TYPE.to_string(),
            predicate: ModulePredicate {
                module: ModuleIdentity {
                    name: module_name.to_string(),
                    version: module_version.to_string(),
                },
                capabilities,
                sbom,
            },
        }
    }

    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).expect("a module attestation always serializes")
    }

    pub fn parse(raw: &[u8]) -> Result<ModuleAttestation, AttestationError> {
        let statement: ModuleAttestation = serde_json::from_slice(raw)
            .map_err(|e| malformed(format!("attestation statement: invalid JSON: {e}")))?;
        if statement.statement_type != STATEMENT_TYPE {
            return Err(malformed(format!(
                "attestation statement: _type {:?} is not {STATEMENT_TYPE:?}",
                statement.statement_type
            )));
        }
        if statement.predicate_type != MODULE_PREDICATE_TYPE {
            return Err(malformed(format!(
                "attestation statement: predicateType {:?} is not {MODULE_PREDICATE_TYPE:?}",
                statement.predicate_type
            )));
        }
        if statement.subject.len() != 1 {
            return Err(malformed(format!(
                "attestation statement: exactly one subject is required, got {}",
                statement.subject.len()
            )));
        }
        Ok(statement)
    }
}

/// What the manifest says the artifact must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpectedArtifact<'a> {
    /// The artifact's file name (the statement subject's `name`).
    pub name: &'a str,
    pub module_name: &'a str,
    pub module_version: &'a str,
    /// The reviewed sidecar's capability names (the binding).
    pub capabilities: &'a [String],
}

/// The full rule: signature, subject digest, module identity, capability set
/// and (when the statement names one) the SBOM digest.
///
/// The caller has already decided that an attestation is *required* or
/// *forbidden* for this artifact; this function verifies one that exists.
pub fn verify_attestation(
    statement_path: &Path,
    artifact_path: &Path,
    expected: &ExpectedArtifact<'_>,
    trust: &TrustRoot,
) -> Result<ModuleAttestation, AttestationError> {
    let statement_bytes = std::fs::read(statement_path).map_err(|e| {
        malformed(format!(
            "attestation statement {}: {e}",
            statement_path.display()
        ))
    })?;
    let envelope_path = signature_path(statement_path);
    let envelope_json = std::fs::read_to_string(&envelope_path).map_err(|e| {
        malformed(format!(
            "signature envelope {}: {e}",
            envelope_path.display()
        ))
    })?;
    verify_message(&envelope_json, &statement_bytes, trust)?;

    let statement = ModuleAttestation::parse(&statement_bytes)?;
    let subject = &statement.subject[0];
    if subject.name != expected.name {
        return Err(AttestationError::new(
            SUBJECT_MISMATCH,
            format!(
                "the statement names subject {:?}, but the artifact is {:?}",
                subject.name, expected.name
            ),
        ));
    }
    let artifact = std::fs::read(artifact_path).map_err(|e| {
        AttestationError::new(
            SUBJECT_MISMATCH,
            format!("cannot hash artifact {}: {e}", artifact_path.display()),
        )
    })?;
    let actual = sha256_hex(&artifact);
    if subject.digest.sha256 != actual {
        return Err(AttestationError::new(
            SUBJECT_MISMATCH,
            format!(
                "the statement attests sha256 {}, but the artifact hashes to {actual}",
                subject.digest.sha256
            ),
        ));
    }

    let module = &statement.predicate.module;
    trust.check_anti_replay(&module.version)?;
    if module.name != expected.module_name || module.version != expected.module_version {
        return Err(AttestationError::new(
            MANIFEST_MISMATCH,
            format!(
                "the statement attests module {:?} {}, but the manifest declares {:?} {}",
                module.name, module.version, expected.module_name, expected.module_version
            ),
        ));
    }

    let attested = normalized(&statement.predicate.capabilities);
    let manifest = normalized(expected.capabilities);
    if attested != manifest {
        let extra: Vec<&str> = attested
            .iter()
            .filter(|capability| !manifest.contains(capability))
            .map(String::as_str)
            .collect();
        let missing: Vec<&str> = manifest
            .iter()
            .filter(|capability| !attested.contains(capability))
            .map(String::as_str)
            .collect();
        return Err(AttestationError::new(
            CAPABILITY_MISMATCH,
            format!(
                "the attested capability set diverges from the manifest (attested only: {extra:?}; manifest only: {missing:?})"
            ),
        ));
    }

    if let Some(sbom) = &statement.predicate.sbom {
        if sbom.file.is_empty()
            || sbom.file.contains('/')
            || sbom.file.contains('\\')
            || sbom.file == ".."
        {
            return Err(malformed(format!(
                "attestation statement: sbom file {:?} must be a plain file name beside the statement",
                sbom.file
            )));
        }
        let sbom_path = statement_path
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .join(&sbom.file);
        let bytes = std::fs::read(&sbom_path).map_err(|e| {
            AttestationError::new(
                SBOM_MISMATCH,
                format!("cannot read attested SBOM {}: {e}", sbom_path.display()),
            )
        })?;
        let actual = sha256_hex(&bytes);
        if sbom.sha256 != actual {
            return Err(AttestationError::new(
                SBOM_MISMATCH,
                format!(
                    "the statement attests SBOM {} at sha256 {}, but it hashes to {actual}",
                    sbom.file, sbom.sha256
                ),
            ));
        }
    }

    Ok(statement)
}

fn normalized(capabilities: &[String]) -> Vec<String> {
    let mut out = capabilities.to_vec();
    out.sort();
    out.dedup();
    out
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex_encode(&hasher.finalize())
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if text.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let bytes = text.as_bytes();
    for pair in bytes.chunks(2) {
        let hi = (pair[0] as char).to_digit(16)?;
        let lo = (pair[1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
}

/// Verify a detached 64-byte Ed25519 `signature` over `message` with a 32-byte
/// hex-encoded public key.
///
/// This is the one primitive every release/attestation verifier needs, exported
/// so a dependent crate can verify without taking its own `ring` edge. `release`
/// uses it through `ArtifactProvenanceVerifier`; keeping the implementation here
/// means there is exactly one Ed25519 verify path in the workspace.
pub fn verify_ed25519(public_key_hex: &str, message: &[u8], signature: &[u8]) -> bool {
    let Some(public_key) = hex_decode(public_key_hex) else {
        return false;
    };
    if public_key.len() != 32 || signature.len() != 64 {
        return false;
    }
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, public_key)
        .verify(message, signature)
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_ID: &str = "release-test";
    const CAPABILITIES: [&str; 2] = ["notes.read", "notes.write"];

    fn temp_dir(tag: &str) -> PathBuf {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "kelson-attest-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_seed(&[seed; 32]).expect("a fixed seed is a valid Ed25519 key")
    }

    fn trust_for(keys: &[(&str, &SigningKey)]) -> TrustRoot {
        let mut raw = String::new();
        for (id, signing) in keys {
            raw.push_str(&format!(
                "[[key]]\nid = \"{id}\"\npublic_key = \"{}\"\n",
                signing.public_key_hex()
            ));
        }
        TrustRoot::from_toml(&raw).expect("the fixture trust root parses")
    }

    fn capabilities() -> Vec<String> {
        CAPABILITIES.iter().map(|c| c.to_string()).collect()
    }

    /// The shared Ed25519 primitive is a real verifier, not a stub: it accepts a
    /// genuine signature and refuses a tampered message, a wrong key and a
    /// malformed signature length. `release` depends on this via
    /// `ArtifactProvenanceVerifier` after dropping its own `ring` edge.
    #[test]
    fn verify_ed25519_accepts_a_real_signature_and_refuses_tampering() {
        let signing = key(7);
        let message = b"release manifest bytes";
        let envelope = signing.sign(KEY_ID, message);
        let signature = hex_decode(&envelope.sig).unwrap();
        let public_key = signing.public_key_hex();

        assert!(verify_ed25519(&public_key, message, &signature));

        // Tampered message: same key and signature, different bytes.
        assert!(!verify_ed25519(&public_key, b"tampered", &signature));
        // Wrong key still fails even for the genuine message.
        assert!(!verify_ed25519(&key(8).public_key_hex(), message, &signature));
        // A truncated signature is refused rather than panicking.
        assert!(!verify_ed25519(&public_key, message, &signature[..63]));
        // A non-hex public key is refused.
        assert!(!verify_ed25519("not-hex", message, &signature));
    }

    fn expected<'a>(name: &'a str, capabilities: &'a [String]) -> ExpectedArtifact<'a> {
        ExpectedArtifact {
            name,
            module_name: "notes",
            module_version: "0.1.0",
            capabilities,
        }
    }

    /// Write artifact + statement + signature the way a reviewed release
    /// would, and return the statement path.
    fn stage(
        dir: &Path,
        artifact_bytes: &[u8],
        signing: &SigningKey,
        capabilities: &[String],
    ) -> PathBuf {
        std::fs::write(dir.join("notes.wasm"), artifact_bytes).unwrap();
        let digest = sha256_hex(artifact_bytes);
        let statement =
            ModuleAttestation::new("notes.wasm", &digest, "notes", "0.1.0", capabilities, None);
        let bytes = statement.to_json_pretty().into_bytes();
        let path = dir.join("notes.attestation.json");
        std::fs::write(&path, &bytes).unwrap();
        let envelope = signing.sign(KEY_ID, &bytes);
        std::fs::write(signature_path(&path), envelope.to_json_pretty()).unwrap();
        path
    }

    #[test]
    fn a_signed_statement_verifies_and_every_divergence_is_refused() {
        let dir = temp_dir("rule");
        let signing = key(7);
        let trust = trust_for(&[(KEY_ID, &signing)]);
        let caps = capabilities();
        let statement = stage(&dir, b"compiled notes binary", &signing, &caps);
        let artifact = dir.join("notes.wasm");
        let expected_ok = expected("notes.wasm", &caps);

        let verified = verify_attestation(&statement, &artifact, &expected_ok, &trust)
            .expect("the reviewed artifact verifies");
        assert_eq!(verified.predicate.module.name, "notes");

        // Tampered bytes: the subject digest no longer matches the artifact.
        std::fs::write(&artifact, b"tampered notes binary").unwrap();
        let err = verify_attestation(&statement, &artifact, &expected_ok, &trust).unwrap_err();
        assert_eq!(err.code, SUBJECT_MISMATCH, "{}", err.message);
        std::fs::write(&artifact, b"compiled notes binary").unwrap();

        // The subject must name the artifact.
        let wrong_name = expected("other.wasm", &caps);
        let err = verify_attestation(&statement, &artifact, &wrong_name, &trust).unwrap_err();
        assert_eq!(err.code, SUBJECT_MISMATCH, "{}", err.message);

        // Attested capability set diverges: one extra, one missing.
        let mut extra = caps.clone();
        extra.push("consent.record".to_string());
        let err = verify_attestation(
            &statement,
            &artifact,
            &expected("notes.wasm", &extra),
            &trust,
        )
        .unwrap_err();
        assert_eq!(err.code, CAPABILITY_MISMATCH, "{}", err.message);
        assert!(err.message.contains("consent.record"), "{}", err.message);

        let fewer = vec!["notes.read".to_string()];
        let err = verify_attestation(
            &statement,
            &artifact,
            &expected("notes.wasm", &fewer),
            &trust,
        )
        .unwrap_err();
        assert_eq!(err.code, CAPABILITY_MISMATCH, "{}", err.message);
        assert!(err.message.contains("notes.write"), "{}", err.message);

        // Manifest identity diverges.
        let mut wrong_version = expected_ok.clone();
        wrong_version.module_version = "0.2.0";
        let err = verify_attestation(&statement, &artifact, &wrong_version, &trust).unwrap_err();
        assert_eq!(err.code, MANIFEST_MISMATCH, "{}", err.message);

        // A signature from a key the trust root does not know is refused.
        let stranger = trust_for(&[("someone-else", &key(9))]);
        let err = verify_attestation(&statement, &artifact, &expected_ok, &stranger).unwrap_err();
        assert_eq!(err.code, UNTRUSTED_KEY, "{}", err.message);

        // Tampered statement bytes break the signature.
        let mut tampered = std::fs::read(&statement).unwrap();
        tampered.push(b' ');
        std::fs::write(&statement, &tampered).unwrap();
        let err = verify_attestation(&statement, &artifact, &expected_ok, &trust).unwrap_err();
        assert_eq!(err.code, BAD_SIGNATURE, "{}", err.message);
    }

    #[test]
    fn the_optional_sbom_digest_is_verified() {
        let dir = temp_dir("sbom");
        let signing = key(7);
        let caps = capabilities();
        std::fs::write(dir.join("notes.wasm"), b"compiled notes binary").unwrap();
        std::fs::write(dir.join("notes.cdx.json"), b"{\"bomFormat\":\"CycloneDX\"}").unwrap();
        let sbom_digest = sha256_hex(b"{\"bomFormat\":\"CycloneDX\"}");
        let statement = ModuleAttestation::new(
            "notes.wasm",
            &sha256_hex(b"compiled notes binary"),
            "notes",
            "0.1.0",
            &caps,
            Some(SbomRef {
                file: "notes.cdx.json".to_string(),
                sha256: sbom_digest.clone(),
            }),
        );
        let bytes = statement.to_json_pretty().into_bytes();
        let path = dir.join("notes.attestation.json");
        std::fs::write(&path, &bytes).unwrap();
        std::fs::write(
            signature_path(&path),
            signing.sign(KEY_ID, &bytes).to_json_pretty(),
        )
        .unwrap();

        let trust = trust_for(&[(KEY_ID, &signing)]);
        verify_attestation(
            &path,
            &dir.join("notes.wasm"),
            &expected("notes.wasm", &caps),
            &trust,
        )
        .expect("the SBOM digest matches");

        // A valid signature does not make a non-canonical digest encoding valid.
        let mut uppercase_digest = statement.clone();
        uppercase_digest.predicate.sbom.as_mut().unwrap().sha256 = sbom_digest.to_ascii_uppercase();
        let uppercase_bytes = uppercase_digest.to_json_pretty().into_bytes();
        std::fs::write(&path, &uppercase_bytes).unwrap();
        std::fs::write(
            signature_path(&path),
            signing.sign(KEY_ID, &uppercase_bytes).to_json_pretty(),
        )
        .unwrap();
        let err = verify_attestation(
            &path,
            &dir.join("notes.wasm"),
            &expected("notes.wasm", &caps),
            &trust,
        )
        .unwrap_err();
        assert_eq!(err.code, SBOM_MISMATCH, "{}", err.message);

        let bytes = statement.to_json_pretty().into_bytes();
        std::fs::write(&path, &bytes).unwrap();
        std::fs::write(
            signature_path(&path),
            signing.sign(KEY_ID, &bytes).to_json_pretty(),
        )
        .unwrap();
        std::fs::write(dir.join("notes.cdx.json"), b"{\"bomFormat\":\"SPDX\"}").unwrap();
        let err = verify_attestation(
            &path,
            &dir.join("notes.wasm"),
            &expected("notes.wasm", &caps),
            &trust,
        )
        .unwrap_err();
        assert_eq!(err.code, SBOM_MISMATCH, "{}", err.message);
    }

    #[test]
    fn a_malformed_trust_root_fails_closed() {
        assert!(matches!(
            TrustRoot::from_toml("[[key]]\nid = \"a\"\npublic_key = \"00\"\n"),
            Err(AttestationError {
                code: MALFORMED,
                ..
            })
        ));
        assert!(matches!(
            TrustRoot::from_toml("[[key]]\nid = \"a\"\n"),
            Err(AttestationError {
                code: MALFORMED,
                ..
            })
        ));
        assert!(matches!(
            TrustRoot::from_toml(""),
            Err(AttestationError {
                code: MALFORMED,
                ..
            })
        ));
        let duplicate = format!(
            "[[key]]\nid = \"a\"\npublic_key = \"{0}\"\n[[key]]\nid = \"a\"\npublic_key = \"{0}\"\n",
            key(7).public_key_hex()
        );
        assert!(TrustRoot::from_toml(&duplicate).is_err());
        let unknown = format!(
            "[[key]]\nid = \"a\"\npublic_key = \"{}\"\nextra = 1\n",
            key(7).public_key_hex()
        );
        assert!(TrustRoot::from_toml(&unknown).is_err());
    }

    #[test]
    fn the_workspace_trust_root_is_optional_but_never_ignored() {
        let root = temp_dir("workspace");
        assert_eq!(TrustRoot::load_workspace(&root).unwrap(), None);

        std::fs::create_dir_all(root.join("trust")).unwrap();
        std::fs::write(root.join(TRUST_ROOT_FILE), "not toml ==").unwrap();
        assert!(TrustRoot::load_workspace(&root).is_err());

        std::fs::write(
            root.join(TRUST_ROOT_FILE),
            format!(
                "[[key]]\nid = \"{KEY_ID}\"\npublic_key = \"{}\"\n",
                key(7).public_key_hex()
            ),
        )
        .unwrap();
        let trust = TrustRoot::load_workspace(&root)
            .unwrap()
            .expect("root loads");
        assert_eq!(trust.len(), 1);
        assert!(trust.key(KEY_ID).is_some());
    }

    #[test]
    fn an_envelope_refuses_unknown_algorithms_and_key_ids() {
        let signing = key(7);
        let trust = trust_for(&[(KEY_ID, &signing)]);
        let mut envelope = signing.sign(KEY_ID, b"payload");
        envelope.verify(&trust, b"payload").expect("roundtrip");

        let mut wrong_alg = envelope.clone();
        wrong_alg.alg = "rs256".to_string();
        assert_eq!(
            wrong_alg.verify(&trust, b"payload").unwrap_err().code,
            MALFORMED
        );

        let mut wrong_key = envelope.clone();
        wrong_key.key_id = "unknown".to_string();
        assert_eq!(
            wrong_key.verify(&trust, b"payload").unwrap_err().code,
            UNTRUSTED_KEY
        );

        envelope.sig = "00".to_string();
        assert_eq!(
            envelope.verify(&trust, b"payload").unwrap_err().code,
            MALFORMED
        );
    }

    #[test]
    fn trust_root_epoch_and_successor_rules_prevent_rollback_and_silent_key_removal() {
        let old_signing = key(31);
        let new_signing = key(32);
        let old_public = old_signing.public_key_hex();
        let new_public = new_signing.public_key_hex();
        let old_root = TrustRoot::from_toml(&format!(
            "[policy]\nmode=\"enforce\"\nepoch=4\n\n[roles]\nartifact-key-release=[\"old\"]\n\n[[key]]\nid=\"old\"\npublic_key=\"{old_public}\"\n"
        )).unwrap();
        let overlap = TrustRoot::from_toml(&format!(
            "[policy]\nmode=\"enforce\"\nepoch=5\n\n[roles]\nartifact-key-release=[\"old\",\"new\"]\n\n[[key]]\nid=\"old\"\npublic_key=\"{old_public}\"\n\n[[key]]\nid=\"new\"\npublic_key=\"{new_public}\"\n"
        )).unwrap();
        assert!(old_root.permits_successor(&overlap, "artifact-key-release"));
        assert!(!overlap.permits_successor(&old_root, "artifact-key-release"));

        let silent_removal = TrustRoot::from_toml(&format!(
            "[policy]\nmode=\"enforce\"\nepoch=6\n\n[roles]\nartifact-key-release=[\"new\"]\n\n[[key]]\nid=\"new\"\npublic_key=\"{new_public}\"\n"
        )).unwrap();
        assert!(!overlap.permits_successor(&silent_removal, "artifact-key-release"));

        let revoked = TrustRoot::from_toml(&format!(
            "[policy]\nmode=\"enforce\"\nepoch=6\nrevoked_keys=[\"old\"]\n\n[roles]\nartifact-key-release=[\"new\"]\n\n[[key]]\nid=\"old\"\npublic_key=\"{old_public}\"\n\n[[key]]\nid=\"new\"\npublic_key=\"{new_public}\"\n"
        )).unwrap();
        assert!(overlap.permits_successor(&revoked, "artifact-key-release"));
        assert!(!revoked.permits_successor(&TrustRoot::from_toml(&format!(
            "[policy]\nmode=\"enforce\"\nepoch=7\n\n[roles]\nartifact-key-release=[\"new\"]\n\n[[key]]\nid=\"new\"\npublic_key=\"{new_public}\"\n"
        )).unwrap(), "artifact-key-release"));
    }

    #[test]
    fn trust_root_rejects_non_positive_epoch() {
        let signing = key(33);
        let raw = format!(
            "[policy]\nmode=\"enforce\"\nepoch=0\n\n[roles]\nroot=[\"root\"]\n\n[[key]]\nid=\"root\"\npublic_key=\"{}\"\n",
            signing.public_key_hex()
        );
        assert!(TrustRoot::from_toml(&raw).is_err());
    }

    #[test]
    fn enforces_explicit_trust_root_policy_and_revocation_and_anti_replay() {
        let missing = std::env::temp_dir().join("keel-no-trust-root-test");
        let _ = std::fs::remove_dir_all(&missing);
        assert_eq!(
            TrustRoot::load_workspace_explicit(&missing)
                .unwrap_err()
                .code,
            NO_TRUST_ROOT
        );

        let signing = key(11);
        let toml = format!(
            "[policy]\nmode = \"enforce\"\nmin_version = \"0.2.0\"\nrevoked_keys = [\"revoked-1\"]\n\n[[publisher]]\nid = \"kelson-dev\"\nkey_ids = [\"{KEY_ID}\"]\n\n[[key]]\nid = \"{KEY_ID}\"\npublic_key = \"{}\"\n\n[[key]]\nid = \"revoked-1\"\npublic_key = \"{}\"\n",
            signing.public_key_hex(),
            key(12).public_key_hex()
        );
        let trust = TrustRoot::from_toml(&toml).expect("valid policy trust root");
        assert_eq!(trust.policy_mode(), TrustPolicyMode::Enforce);
        assert_eq!(trust.publishers().len(), 1);
        assert_eq!(
            trust.check_anti_replay("0.1.0").unwrap_err().code,
            REPLAY_REJECTED
        );
        trust
            .check_anti_replay("0.2.0")
            .expect("min_version allowed");

        let revoked_env = key(12).sign("revoked-1", b"stmt");
        assert_eq!(
            revoked_env.verify(&trust, b"stmt").unwrap_err().code,
            REVOKED_KEY
        );
    }
}
