//! Regional metadata, health tracking, and operational posture.

use super::command::RegionEpoch;
use kernel::identity::RegionId;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Operational status of a regional deployment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegionStatus {
    Active,
    Degraded { reason: String },
    Partitioned,
    Draining,
}

impl RegionStatus {
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Active)
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::Degraded { .. } => "Degraded",
            Self::Partitioned => "Partitioned",
            Self::Draining => "Draining",
        }
    }
}

/// Dynamic record tracking regional health, epoch, sequence, and replication posture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionRecord {
    pub id: RegionId,
    pub epoch: RegionEpoch,
    pub current_sequence: u64,
    pub status: RegionStatus,
    pub last_heartbeat: OffsetDateTime,
    pub replication_lag_ms: u64,
    pub active_nodes: usize,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

impl RegionRecord {
    pub fn new(id: RegionId, now: OffsetDateTime) -> Self {
        Self {
            id,
            epoch: RegionEpoch::initial(),
            current_sequence: 0,
            status: RegionStatus::Active,
            last_heartbeat: now,
            replication_lag_ms: 0,
            active_nodes: 1,
            created_at: now,
            updated_at: now,
        }
    }

    /// Evaluates partition status based on heartbeat age and replication lag thresholds.
    pub fn evaluate_health(
        &mut self,
        heartbeat_timeout_seconds: i64,
        max_lag_ms: u64,
        now: OffsetDateTime,
    ) {
        let age_ms = (now - self.last_heartbeat).whole_milliseconds();
        let timeout_ms = (heartbeat_timeout_seconds as i128) * 1000;

        if age_ms >= timeout_ms {
            self.status = RegionStatus::Partitioned;
        } else if self.replication_lag_ms > max_lag_ms {
            self.status = RegionStatus::Degraded {
                reason: format!(
                    "Replication lag {}ms exceeds ceiling {}ms",
                    self.replication_lag_ms, max_lag_ms
                ),
            };
        } else if matches!(
            self.status,
            RegionStatus::Partitioned | RegionStatus::Degraded { .. }
        ) {
            self.status = RegionStatus::Active;
        }
        self.updated_at = now;
    }
}
