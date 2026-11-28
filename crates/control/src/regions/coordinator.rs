//! Multi-region control plane coordinator enforcing fencing, monotonic sequencing, and deduplication.

use super::command::{
    CommandReceipt, CommandStatus, ControlCommand, ControlCommandId, RegionEpoch,
};
use super::error::ControlPlaneError;
use super::reconciliation::ReconciliationReport;
use super::region::{RegionRecord, RegionStatus};
use kernel::identity::RegionId;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};
use time::OffsetDateTime;

/// Port defining multi-region control plane operations.
#[allow(async_fn_in_trait)]
pub trait RegionalControlPlane: Send + Sync {
    async fn register_region(&self, id: RegionId) -> Result<RegionRecord, ControlPlaneError>;

    async fn submit(&self, command: ControlCommand) -> Result<CommandReceipt, ControlPlaneError>;

    async fn advance_epoch(&self, region: &RegionId) -> Result<RegionEpoch, ControlPlaneError>;

    async fn record_heartbeat(
        &self,
        region: &RegionId,
        lag_ms: u64,
        nodes: usize,
    ) -> Result<(), ControlPlaneError>;

    async fn reconcile(&self, region: &RegionId)
        -> Result<ReconciliationReport, ControlPlaneError>;

    async fn health(&self, region: &RegionId) -> Result<RegionRecord, ControlPlaneError>;
}

/// Thread-safe multi-region control plane coordinator.
#[derive(Debug, Default, Clone)]
pub struct MultiRegionCoordinator {
    regions: Arc<RwLock<HashMap<RegionId, RegionRecord>>>,
    applied_commands: Arc<RwLock<HashSet<ControlCommandId>>>,
    command_log: Arc<RwLock<HashMap<RegionId, Vec<ControlCommand>>>>,
    heartbeat_timeout_seconds: i64,
    max_lag_ceiling_ms: u64,
}

impl MultiRegionCoordinator {
    pub fn new(heartbeat_timeout_seconds: i64, max_lag_ceiling_ms: u64) -> Self {
        Self {
            regions: Arc::new(RwLock::new(HashMap::new())),
            applied_commands: Arc::new(RwLock::new(HashSet::new())),
            command_log: Arc::new(RwLock::new(HashMap::new())),
            heartbeat_timeout_seconds,
            max_lag_ceiling_ms,
        }
    }
}

impl RegionalControlPlane for MultiRegionCoordinator {
    async fn register_region(&self, id: RegionId) -> Result<RegionRecord, ControlPlaneError> {
        let mut regions = self
            .regions
            .write()
            .map_err(|e| ControlPlaneError::Storage(e.to_string()))?;
        if regions.contains_key(&id) {
            return Err(ControlPlaneError::RegionAlreadyRegistered(id));
        }

        let now = OffsetDateTime::now_utc();
        let record = RegionRecord::new(id.clone(), now);
        regions.insert(id.clone(), record.clone());

        let mut log = self
            .command_log
            .write()
            .map_err(|e| ControlPlaneError::Storage(e.to_string()))?;
        log.insert(id, Vec::new());

        Ok(record)
    }

    async fn submit(&self, command: ControlCommand) -> Result<CommandReceipt, ControlPlaneError> {
        let now = OffsetDateTime::now_utc();

        // 1. Expiration check
        if command.is_expired(now) {
            return Err(ControlPlaneError::CommandExpired {
                command_id: *command.id.as_uuid(),
                expired_at: command.expires_at.unix_timestamp(),
                current_time: now.unix_timestamp(),
            });
        }

        // 2. Deduplication check
        {
            let dedup = self
                .applied_commands
                .read()
                .map_err(|e| ControlPlaneError::Storage(e.to_string()))?;
            if dedup.contains(&command.id) {
                return Ok(CommandReceipt {
                    command_id: command.id,
                    region: command.region,
                    applied_sequence: command.sequence,
                    status: CommandStatus::Deduplicated,
                    applied_at: now,
                });
            }
        }

        // 3. Fencing, sequence, and partition check
        let mut regions = self
            .regions
            .write()
            .map_err(|e| ControlPlaneError::Storage(e.to_string()))?;
        let region_record = regions
            .get_mut(&command.region)
            .ok_or_else(|| ControlPlaneError::RegionNotFound(command.region.clone()))?;

        // Health evaluation
        region_record.evaluate_health(self.heartbeat_timeout_seconds, self.max_lag_ceiling_ms, now);

        if matches!(region_record.status, RegionStatus::Partitioned) {
            return Err(ControlPlaneError::RegionPartitioned(command.region));
        }

        // Epoch fencing
        if command.epoch.as_u64() < region_record.epoch.as_u64() {
            return Err(ControlPlaneError::StaleEpoch {
                command_epoch: command.epoch.as_u64(),
                current_epoch: region_record.epoch.as_u64(),
            });
        }

        // Strict monotonic sequence enforcement
        let expected_sequence = region_record.current_sequence + 1;
        if command.sequence != expected_sequence {
            return Err(ControlPlaneError::OutdatedSequence {
                command_seq: command.sequence,
                expected_seq: expected_sequence,
            });
        }

        // 4. Commit command
        region_record.current_sequence = command.sequence;
        region_record.updated_at = now;

        {
            let mut dedup = self
                .applied_commands
                .write()
                .map_err(|e| ControlPlaneError::Storage(e.to_string()))?;
            dedup.insert(command.id);
        }

        {
            let mut log = self
                .command_log
                .write()
                .map_err(|e| ControlPlaneError::Storage(e.to_string()))?;
            if let Some(entries) = log.get_mut(&command.region) {
                entries.push(command.clone());
            }
        }

        Ok(CommandReceipt {
            command_id: command.id,
            region: command.region,
            applied_sequence: command.sequence,
            status: CommandStatus::Applied,
            applied_at: now,
        })
    }

    async fn advance_epoch(&self, region: &RegionId) -> Result<RegionEpoch, ControlPlaneError> {
        let mut regions = self
            .regions
            .write()
            .map_err(|e| ControlPlaneError::Storage(e.to_string()))?;
        let record = regions
            .get_mut(region)
            .ok_or_else(|| ControlPlaneError::RegionNotFound(region.clone()))?;

        let new_epoch = record.epoch.next();
        record.epoch = new_epoch;
        record.current_sequence = 0; // Sequence resets for the new epoch
        record.updated_at = OffsetDateTime::now_utc();

        Ok(new_epoch)
    }

    async fn record_heartbeat(
        &self,
        region: &RegionId,
        lag_ms: u64,
        nodes: usize,
    ) -> Result<(), ControlPlaneError> {
        let now = OffsetDateTime::now_utc();
        let mut regions = self
            .regions
            .write()
            .map_err(|e| ControlPlaneError::Storage(e.to_string()))?;
        let record = regions
            .get_mut(region)
            .ok_or_else(|| ControlPlaneError::RegionNotFound(region.clone()))?;

        record.last_heartbeat = now;
        record.replication_lag_ms = lag_ms;
        record.active_nodes = nodes;
        record.evaluate_health(self.heartbeat_timeout_seconds, self.max_lag_ceiling_ms, now);

        Ok(())
    }

    async fn reconcile(
        &self,
        region: &RegionId,
    ) -> Result<ReconciliationReport, ControlPlaneError> {
        let now = OffsetDateTime::now_utc();
        let regions = self
            .regions
            .read()
            .map_err(|e| ControlPlaneError::Storage(e.to_string()))?;
        let record = regions
            .get(region)
            .ok_or_else(|| ControlPlaneError::RegionNotFound(region.clone()))?;

        if matches!(record.status, RegionStatus::Partitioned) {
            return Ok(ReconciliationReport::new_partitioned(
                region.clone(),
                record.epoch,
                record.current_sequence,
                now,
            ));
        }

        Ok(ReconciliationReport::new_in_sync(
            region.clone(),
            record.epoch,
            record.current_sequence,
            now,
        ))
    }

    async fn health(&self, region: &RegionId) -> Result<RegionRecord, ControlPlaneError> {
        let regions = self
            .regions
            .read()
            .map_err(|e| ControlPlaneError::Storage(e.to_string()))?;
        regions
            .get(region)
            .cloned()
            .ok_or_else(|| ControlPlaneError::RegionNotFound(region.clone()))
    }
}
