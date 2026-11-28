//! Resource-tiered consistency model and multi-region routing (P14.10).

use std::collections::HashMap;
use std::sync::RwLock;

use kernel::identity::RegionId;
use serde::{Deserialize, Serialize};

use super::error::ControlPlaneError;

/// Resource-tiered consistency requirements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConsistencyTier {
    /// Global consensus, single-leader authority. Non-leader writes redirected to leader.
    Linearizable,
    /// Region primary with synchronous local durability.
    Strong,
    /// Bounded staleness asynchronous replication (max permitted lag in milliseconds).
    BoundedStaleness { max_lag_ms: u64 },
    /// Best-effort eventual consistency without bounded lag guarantee.
    Eventual,
}

/// Routing outcome determined by the consistency router.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoutingDecision {
    /// Safe to execute on the local regional node.
    ExecuteLocally,
    /// Operation must be routed to the global primary leader region.
    RedirectToLeader(RegionId),
    /// Read rejected because replica lag exceeds configured bounded staleness threshold.
    RejectStaleRead {
        current_lag_ms: u64,
        max_permitted_ms: u64,
    },
}

/// Multi-region event and consistency router.
#[derive(Debug)]
pub struct MultiRegionEventRouter {
    primary_leader_region: RwLock<RegionId>,
    regional_replication_lag: RwLock<HashMap<RegionId, u64>>,
}

impl MultiRegionEventRouter {
    pub fn new(primary_leader: RegionId) -> Self {
        Self {
            primary_leader_region: RwLock::new(primary_leader),
            regional_replication_lag: RwLock::new(HashMap::new()),
        }
    }

    /// Updates the measured replication lag for a specific region.
    pub fn update_replication_lag(&self, region: &RegionId, lag_ms: u64) {
        let mut map = self.regional_replication_lag.write().unwrap();
        map.insert(region.clone(), lag_ms);
    }

    /// Changes the global primary leader region.
    pub fn set_primary_leader(&self, leader: RegionId) {
        let mut guard = self.primary_leader_region.write().unwrap();
        *guard = leader;
    }

    /// Evaluates routing policy for an operation based on consistency tier and operation type.
    pub fn evaluate_routing(
        &self,
        local_region: &RegionId,
        tier: &ConsistencyTier,
        is_write: bool,
    ) -> Result<RoutingDecision, ControlPlaneError> {
        let primary = self.primary_leader_region.read().unwrap().clone();

        match tier {
            ConsistencyTier::Linearizable => {
                if is_write {
                    if local_region == &primary {
                        Ok(RoutingDecision::ExecuteLocally)
                    } else {
                        Ok(RoutingDecision::RedirectToLeader(primary))
                    }
                } else {
                    // Linearizable read: must read from primary
                    if local_region == &primary {
                        Ok(RoutingDecision::ExecuteLocally)
                    } else {
                        Ok(RoutingDecision::RedirectToLeader(primary))
                    }
                }
            }
            ConsistencyTier::Strong => {
                // Strong writes execute on local region primary
                Ok(RoutingDecision::ExecuteLocally)
            }
            ConsistencyTier::BoundedStaleness { max_lag_ms } => {
                if is_write {
                    Ok(RoutingDecision::ExecuteLocally)
                } else {
                    // Check local replication lag
                    let lag = {
                        let map = self.regional_replication_lag.read().unwrap();
                        map.get(local_region).copied().unwrap_or(0)
                    };

                    if lag > *max_lag_ms {
                        Ok(RoutingDecision::RejectStaleRead {
                            current_lag_ms: lag,
                            max_permitted_ms: *max_lag_ms,
                        })
                    } else {
                        Ok(RoutingDecision::ExecuteLocally)
                    }
                }
            }
            ConsistencyTier::Eventual => Ok(RoutingDecision::ExecuteLocally),
        }
    }
}
