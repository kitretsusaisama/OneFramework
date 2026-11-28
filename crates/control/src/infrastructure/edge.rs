//! Governed edge computing, bounded offline execution leases, and reconnection recovery (P16.6).

use kernel::infra::InfrastructureError;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Operational connectivity and quarantine status of an edge node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EdgeNodeStatus {
    Online,
    DisconnectedExecuting,
    Quarantined { reason: String },
    Reconciled,
}

/// Cryptographically bounded authorization lease permitting offline operations during network severance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeOfflineLease {
    pub node_id: String,
    pub granted_at_epoch_ms: u64,
    pub expires_at_epoch_ms: u64,
    pub allowed_offline_operations: Vec<String>,
}

/// Node registration record tracked by the edge coordinator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeNodeRecord {
    pub node_id: String,
    pub status: EdgeNodeStatus,
    pub active_lease: EdgeOfflineLease,
}

/// Central coordinator governing distributed edge fleets, offline timeouts, and quarantine boundaries.
#[derive(Debug, Default, Clone)]
pub struct EdgeCoordinator {
    nodes: Arc<RwLock<HashMap<String, EdgeNodeRecord>>>,
}

impl EdgeCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an edge node with an initial offline authorization lease.
    pub fn register_node(&self, lease: EdgeOfflineLease) {
        let mut map = self.nodes.write().unwrap();
        let record = EdgeNodeRecord {
            node_id: lease.node_id.clone(),
            status: EdgeNodeStatus::Online,
            active_lease: lease,
        };
        map.insert(record.node_id.clone(), record);
    }

    /// Asserts whether an edge node is permitted to execute an operation while disconnected.
    pub fn validate_offline_execution(
        &self,
        node_id: &str,
        operation: &str,
        current_epoch_ms: u64,
    ) -> Result<(), InfrastructureError> {
        let map = self.nodes.read().unwrap();
        let record = map
            .get(node_id)
            .ok_or_else(|| InfrastructureError::ResourceNotFound {
                resource_id: node_id.to_string(),
            })?;

        // 1. Check quarantine status
        if let EdgeNodeStatus::Quarantined { ref reason } = record.status {
            return Err(InfrastructureError::PermissionDenied {
                reason: format!("Edge node '{}' is quarantined: {}", node_id, reason),
            });
        }

        // 2. Check offline lease validity expiration
        if current_epoch_ms > record.active_lease.expires_at_epoch_ms {
            return Err(InfrastructureError::StaleEdgeAuthority {
                edge_node_id: node_id.to_string(),
                lease_expired_at: record.active_lease.expires_at_epoch_ms,
            });
        }

        // 3. Check permitted offline operations
        if !record
            .active_lease
            .allowed_offline_operations
            .iter()
            .any(|op| op == operation)
        {
            return Err(InfrastructureError::UnsupportedCapability {
                provider: "linux-edge".to_string(),
                operation: format!("offline_execution_of_{}", operation),
            });
        }

        Ok(())
    }

    /// Quarantines a compromised or unverified edge node immediately fail-closed.
    pub fn quarantine_node(&self, node_id: &str, reason: impl Into<String>) -> bool {
        let mut map = self.nodes.write().unwrap();
        if let Some(record) = map.get_mut(node_id) {
            record.status = EdgeNodeStatus::Quarantined {
                reason: reason.into(),
            };
            true
        } else {
            false
        }
    }

    /// Reconciles an edge node upon WAN reconnection, ingesting offline telemetry.
    pub fn reconcile_reconnected_node(
        &self,
        node_id: &str,
        offline_ops_count: usize,
    ) -> Result<String, InfrastructureError> {
        let mut map = self.nodes.write().unwrap();
        let record = map
            .get_mut(node_id)
            .ok_or_else(|| InfrastructureError::ResourceNotFound {
                resource_id: node_id.to_string(),
            })?;

        if let EdgeNodeStatus::Quarantined { ref reason } = record.status {
            return Err(InfrastructureError::PermissionDenied {
                reason: format!(
                    "Cannot reconcile quarantined node '{}': {}",
                    node_id, reason
                ),
            });
        }

        record.status = EdgeNodeStatus::Reconciled;
        Ok(format!(
            "Successfully reconciled {} offline operations for edge node '{}'",
            offline_ops_count, node_id
        ))
    }
}
