//! Enterprise backup manifest and integrity verification (P10.9).

use crate::recovery::error::RecoveryError;
use kernel::digest::ContentDigest;
use kernel::identity::{EnvironmentId, OrganizationId, RegionId, TenantId};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

/// Strongly typed backup manifest identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BackupManifestId(Uuid);

impl BackupManifestId {
    /// Generates a new UUIDv7 manifest ID.
    pub fn new_v7() -> Self {
        Self(Uuid::now_v7())
    }

    /// Wraps an existing Uuid.
    pub const fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    /// Exposes inner Uuid.
    pub fn as_uuid(&self) -> &Uuid {
        &self.0
    }
}

impl fmt::Display for BackupManifestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for BackupManifestId {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Uuid::parse_str(s).map(Self)
    }
}

/// Categorical components comprising a system or tenant backup.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BackupComponentType {
    Database,
    BlobStorage,
    Metadata,
    AuditChain,
    TenantPartition { tenant_id: TenantId },
}

impl fmt::Display for BackupComponentType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database => write!(f, "database"),
            Self::BlobStorage => write!(f, "blob_storage"),
            Self::Metadata => write!(f, "metadata"),
            Self::AuditChain => write!(f, "audit_chain"),
            Self::TenantPartition { tenant_id } => write!(f, "tenant_partition:{tenant_id}"),
        }
    }
}

/// Description and cryptographic checksum of an individual backup component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupComponent {
    pub component_type: BackupComponentType,
    pub size_bytes: u64,
    pub checksum_sha256: String,
    pub path_or_uri: String,
}

/// Scope of a backup: whole organization or isolated single tenant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackupScope {
    Organization {
        organization_id: OrganizationId,
        environment_id: EnvironmentId,
    },
    Tenant {
        organization_id: OrganizationId,
        environment_id: EnvironmentId,
        tenant_id: TenantId,
    },
}

/// SLA, retention, and replication policies for backups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupPolicy {
    pub rpo_target_seconds: u32,
    pub rto_target_seconds: u32,
    pub retention_days: u32,
    pub geo_replicated: bool,
    pub target_regions: Vec<RegionId>,
}

impl Default for BackupPolicy {
    fn default() -> Self {
        Self {
            rpo_target_seconds: 300,  // 5 min
            rto_target_seconds: 1800, // 30 min
            retention_days: 30,
            geo_replicated: false,
            target_regions: Vec::new(),
        }
    }
}

/// Cryptographically sealed backup manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupManifest {
    pub manifest_id: BackupManifestId,
    pub scope: BackupScope,
    pub policy: BackupPolicy,
    pub created_at: SystemTime,
    pub expires_at: SystemTime,
    pub total_size_bytes: u64,
    pub components: Vec<BackupComponent>,
    pub rpo_lag_seconds: u32,
    pub manifest_digest_sha256: String,
}

impl BackupManifest {
    /// Creates and cryptographically seals a new backup manifest.
    pub fn new(
        manifest_id: BackupManifestId,
        scope: BackupScope,
        policy: BackupPolicy,
        created_at: SystemTime,
        components: Vec<BackupComponent>,
        rpo_lag_seconds: u32,
    ) -> Self {
        let retention_duration = Duration::from_secs(policy.retention_days as u64 * 86400);
        let expires_at = created_at + retention_duration;
        let total_size_bytes = components.iter().map(|c| c.size_bytes).sum();

        let mut manifest = Self {
            manifest_id,
            scope,
            policy,
            created_at,
            expires_at,
            total_size_bytes,
            components,
            rpo_lag_seconds,
            manifest_digest_sha256: String::new(),
        };

        manifest.manifest_digest_sha256 = manifest.compute_manifest_digest();
        manifest
    }

    /// Computes the deterministic SHA-256 digest of this manifest.
    pub fn compute_manifest_digest(&self) -> String {
        let ts_nanos = self
            .created_at
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();

        let scope_str = match &self.scope {
            BackupScope::Organization {
                organization_id,
                environment_id,
            } => {
                format!("org:{organization_id}:{environment_id}")
            }
            BackupScope::Tenant {
                organization_id,
                environment_id,
                tenant_id,
            } => {
                format!("tenant:{organization_id}:{environment_id}:{tenant_id}")
            }
        };

        let mut components_sorted = self.components.clone();
        components_sorted
            .sort_by(|a, b| format!("{}", a.component_type).cmp(&format!("{}", b.component_type)));

        let mut components_preimage = String::new();
        for c in &components_sorted {
            components_preimage.push_str(&format!(
                "|{}:{}:{}",
                c.component_type, c.size_bytes, c.checksum_sha256
            ));
        }

        let preimage = format!(
            "{}:{}:{ts_nanos}:{}:{}:{components_preimage}",
            self.manifest_id, scope_str, self.total_size_bytes, self.rpo_lag_seconds
        );

        ContentDigest::of_bytes(preimage.as_bytes()).to_hex()
    }

    /// Verifies that the manifest has not been tampered with.
    pub fn verify_manifest_integrity(&self) -> Result<(), RecoveryError> {
        let computed = self.compute_manifest_digest();
        if computed != self.manifest_digest_sha256 {
            return Err(RecoveryError::ManifestDigestMismatch {
                expected: self.manifest_digest_sha256.clone(),
                actual: computed,
            });
        }
        Ok(())
    }

    /// Verifies the checksum of a specific component's actual content bytes.
    pub fn verify_component_checksum(
        &self,
        component_type: &BackupComponentType,
        actual_bytes: &[u8],
    ) -> Result<(), RecoveryError> {
        let component = self
            .components
            .iter()
            .find(|c| &c.component_type == component_type)
            .ok_or_else(|| RecoveryError::ComponentNotFound {
                component: format!("{component_type}"),
            })?;

        let actual_checksum = ContentDigest::of_bytes(actual_bytes).to_hex();
        if actual_checksum != component.checksum_sha256 {
            return Err(RecoveryError::ComponentChecksumMismatch {
                component: format!("{component_type}"),
                expected: component.checksum_sha256.clone(),
                actual: actual_checksum,
            });
        }

        Ok(())
    }

    /// Checks if the backup has expired.
    pub fn is_expired(&self, now: SystemTime) -> bool {
        now >= self.expires_at
    }
}
