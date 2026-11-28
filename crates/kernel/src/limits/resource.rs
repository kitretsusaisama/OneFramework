//! Resource specifications and bounds.

use serde::{Deserialize, Serialize};

/// Classification of resource limit types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ResourceKind {
    MemoryBytes,
    CpuTimeMillis,
    WallClockDurationMillis,
    DatabaseQueries,
    OutboundHttpCalls,
    DiskBytes,
}
