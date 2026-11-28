//! Multi-region divergence detection and reconciliation report.

use super::command::RegionEpoch;
use kernel::identity::RegionId;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Convergence status of a regional control plane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReconciliationStatus {
    InSync,
    Diverged { missing_sequences: Vec<u64> },
    Partitioned,
}

impl ReconciliationStatus {
    pub fn is_in_sync(&self) -> bool {
        matches!(self, Self::InSync)
    }
}

/// Comprehensive report on regional command alignment and fleet convergence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconciliationReport {
    pub region: RegionId,
    pub epoch: RegionEpoch,
    pub last_applied_sequence: u64,
    pub pending_commands: usize,
    pub status: ReconciliationStatus,
    pub divergent_nodes: Vec<String>,
    pub reconciled_at: OffsetDateTime,
}

impl ReconciliationReport {
    pub fn new_in_sync(
        region: RegionId,
        epoch: RegionEpoch,
        last_applied_sequence: u64,
        now: OffsetDateTime,
    ) -> Self {
        Self {
            region,
            epoch,
            last_applied_sequence,
            pending_commands: 0,
            status: ReconciliationStatus::InSync,
            divergent_nodes: Vec::new(),
            reconciled_at: now,
        }
    }

    pub fn new_diverged(
        region: RegionId,
        epoch: RegionEpoch,
        last_applied_sequence: u64,
        missing: Vec<u64>,
        now: OffsetDateTime,
    ) -> Self {
        let pending = missing.len();
        Self {
            region,
            epoch,
            last_applied_sequence,
            pending_commands: pending,
            status: ReconciliationStatus::Diverged {
                missing_sequences: missing,
            },
            divergent_nodes: Vec::new(),
            reconciled_at: now,
        }
    }

    pub fn new_partitioned(
        region: RegionId,
        epoch: RegionEpoch,
        last_applied_sequence: u64,
        now: OffsetDateTime,
    ) -> Self {
        Self {
            region,
            epoch,
            last_applied_sequence,
            pending_commands: 0,
            status: ReconciliationStatus::Partitioned,
            divergent_nodes: Vec::new(),
            reconciled_at: now,
        }
    }
}
