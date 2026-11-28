//! Storage portability, multi-cloud data migration, and integrity verification (P16.9).

use kernel::infra::{InfrastructureError, ProviderId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Storage tier abstraction across heterogeneous providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StorageClassKind {
    Block,
    File,
    Object,
}

/// Specification for cross-provider storage volume migration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoragePortabilitySpec {
    pub volume_id: String,
    pub storage_class: StorageClassKind,
    pub source_provider: ProviderId,
    pub target_provider: ProviderId,
    pub source_checksum_sha256: String,
    pub size_bytes: u64,
}

/// Lifecycle phases of a cross-cloud storage migration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MigrationPhase {
    Pending,
    Synchronizing,
    IntegrityVerified,
    CutoverComplete,
    RolledBack { reason: String },
}

/// Active record of an in-flight storage migration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageMigrationRecord {
    pub migration_id: String,
    pub spec: StoragePortabilitySpec,
    pub phase: MigrationPhase,
}

/// Coordinator ensuring data integrity and safe cutover during storage migrations.
#[derive(Debug, Default, Clone)]
pub struct StoragePortabilityCoordinator {
    migrations: Arc<RwLock<HashMap<String, StorageMigrationRecord>>>,
}

impl StoragePortabilityCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Initiates a new storage portability migration.
    pub fn initiate_migration(&self, spec: StoragePortabilitySpec) -> String {
        let migration_id = format!("mig-{}", spec.volume_id);
        let record = StorageMigrationRecord {
            migration_id: migration_id.clone(),
            spec,
            phase: MigrationPhase::Synchronizing,
        };
        let mut map = self.migrations.write().unwrap();
        map.insert(migration_id.clone(), record);
        migration_id
    }

    /// Verifies the cryptographic digest of the target copy before cutover is permitted.
    pub fn verify_integrity(
        &self,
        migration_id: &str,
        target_checksum_sha256: &str,
    ) -> Result<(), InfrastructureError> {
        let mut map = self.migrations.write().unwrap();
        let record =
            map.get_mut(migration_id)
                .ok_or_else(|| InfrastructureError::ResourceNotFound {
                    resource_id: migration_id.to_string(),
                })?;

        if record.spec.source_checksum_sha256 != target_checksum_sha256 {
            record.phase = MigrationPhase::RolledBack {
                reason: format!(
                    "Checksum mismatch: expected {}, actual {}",
                    record.spec.source_checksum_sha256, target_checksum_sha256
                ),
            };
            return Err(InfrastructureError::ProvisioningFailed {
                reason: "Data integrity verification failed: target checksum does not match source"
                    .to_string(),
            });
        }

        record.phase = MigrationPhase::IntegrityVerified;
        Ok(())
    }

    /// Commits the migration cutover, safely transferring primary traffic to target storage.
    pub fn commit_cutover(&self, migration_id: &str) -> Result<(), InfrastructureError> {
        let mut map = self.migrations.write().unwrap();
        let record =
            map.get_mut(migration_id)
                .ok_or_else(|| InfrastructureError::ResourceNotFound {
                    resource_id: migration_id.to_string(),
                })?;

        if record.phase != MigrationPhase::IntegrityVerified {
            return Err(InfrastructureError::PermissionDenied {
                reason: format!("Cannot cut over migration in phase {:?}", record.phase),
            });
        }

        record.phase = MigrationPhase::CutoverComplete;
        Ok(())
    }

    /// Aborts an in-flight migration and reverts traffic to source storage.
    pub fn abort_and_rollback(&self, migration_id: &str, reason: &str) -> bool {
        let mut map = self.migrations.write().unwrap();
        if let Some(record) = map.get_mut(migration_id) {
            record.phase = MigrationPhase::RolledBack {
                reason: reason.to_string(),
            };
            true
        } else {
            false
        }
    }

    /// Retrieves current migration phase.
    pub fn get_phase(&self, migration_id: &str) -> Option<MigrationPhase> {
        let map = self.migrations.read().unwrap();
        map.get(migration_id).map(|r| r.phase.clone())
    }
}
