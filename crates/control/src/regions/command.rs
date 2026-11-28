//! Control plane commands, monotonic sequencing, and receipts.

use kernel::identity::{EnvironmentId, GenerationId, RegionId};
use serde::{Deserialize, Serialize};
use std::fmt;
use time::OffsetDateTime;
use uuid::Uuid;

/// Monotonically increasing epoch counter for leadership fencing and split-brain prevention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RegionEpoch(pub u64);

impl RegionEpoch {
    pub const fn initial() -> Self {
        Self(1)
    }

    pub fn next(&self) -> Self {
        Self(self.0 + 1)
    }

    pub fn as_u64(&self) -> u64 {
        self.0
    }
}

impl fmt::Display for RegionEpoch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Unique command identifier for deduplication and tracing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ControlCommandId(pub Uuid);

impl ControlCommandId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }

    pub fn as_uuid(&self) -> &Uuid {
        &self.0
    }
}

impl Default for ControlCommandId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for ControlCommandId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Typed payloads dispatchable to regional control planes and node fleets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommandPayload {
    PromoteGeneration {
        environment_id: EnvironmentId,
        generation_id: GenerationId,
    },
    QuarantineExtension {
        extension_id: String,
        reason: String,
    },
    DrainNode {
        node_id: String,
        deadline_seconds: u32,
    },
    UpdatePolicyOverlay {
        policy_name: String,
        overlay_json: String,
    },
    Custom {
        action: String,
        payload: String,
    },
}

/// A versioned, sequenced, and bounded command issued by the global control plane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlCommand {
    pub id: ControlCommandId,
    pub region: RegionId,
    pub epoch: RegionEpoch,
    pub sequence: u64,
    pub payload: CommandPayload,
    pub issued_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

impl ControlCommand {
    pub fn new(
        id: ControlCommandId,
        region: RegionId,
        epoch: RegionEpoch,
        sequence: u64,
        payload: CommandPayload,
        ttl_seconds: i64,
        now: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            region,
            epoch,
            sequence,
            payload,
            issued_at: now,
            expires_at: now + time::Duration::seconds(ttl_seconds),
        }
    }

    /// Checks whether the command has expired according to current wall-clock time.
    pub fn is_expired(&self, now: OffsetDateTime) -> bool {
        now > self.expires_at
    }
}

/// Execution status reported in a command receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommandStatus {
    Applied,
    Deduplicated,
    Rejected(String),
    Expired,
}

/// Formal receipt returned upon submission and regional handling of a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandReceipt {
    pub command_id: ControlCommandId,
    pub region: RegionId,
    pub applied_sequence: u64,
    pub status: CommandStatus,
    pub applied_at: OffsetDateTime,
}
