//! Multi-region control plane error catalog.

use kernel::identity::RegionId;
use thiserror::Error;
use uuid::Uuid;

/// Errors arising within multi-region control plane coordination and command dispatch.
#[derive(Debug, Error, PartialEq, Eq, Clone)]
pub enum ControlPlaneError {
    #[error("Region '{0}' is not registered")]
    RegionNotFound(RegionId),

    #[error("Region '{0}' is already registered")]
    RegionAlreadyRegistered(RegionId),

    #[error("Stale command epoch {command_epoch}; current region epoch is {current_epoch}")]
    StaleEpoch {
        command_epoch: u64,
        current_epoch: u64,
    },

    #[error("Outdated or discontinuous command sequence: received {command_seq}, expected {expected_seq}")]
    OutdatedSequence {
        command_seq: u64,
        expected_seq: u64,
    },

    #[error("Control command {command_id} expired at {expired_at}; current time is {current_time}")]
    CommandExpired {
        command_id: Uuid,
        expired_at: i64,
        current_time: i64,
    },

    #[error("Region '{0}' is partitioned from control plane authority")]
    RegionPartitioned(RegionId),

    #[error("Control command {0} was already applied (deduplicated)")]
    CommandDeduplicated(Uuid),

    #[error("Storage error: {0}")]
    Storage(String),
}
