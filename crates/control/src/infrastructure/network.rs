//! Infrastructure network fabric, default-deny security policy, and partition handling (P16.8).

use kernel::infra::InfrastructureError;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

/// Explicit authorization rule permitting cross-boundary network traffic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkPolicyRule {
    pub rule_id: String,
    pub source_tenant: String,
    pub destination_tenant: String,
    pub port: u16,
    pub allowed: bool,
}

/// The infrastructure network fabric enforcing default-deny micro-segmentation.
#[derive(Debug, Default, Clone)]
pub struct NetworkSecurityFabric {
    rules: Arc<RwLock<HashMap<String, NetworkPolicyRule>>>,
    partitioned_clusters: Arc<RwLock<HashSet<(String, String)>>>,
}

impl NetworkSecurityFabric {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an explicit network policy rule.
    pub fn add_rule(&self, rule: NetworkPolicyRule) {
        let mut map = self.rules.write().unwrap();
        map.insert(rule.rule_id.clone(), rule);
    }

    /// Simulates a bidirectional network partition between two clusters.
    pub fn inject_partition(&self, cluster_a: &str, cluster_b: &str) {
        let mut set = self.partitioned_clusters.write().unwrap();
        set.insert((cluster_a.to_string(), cluster_b.to_string()));
        set.insert((cluster_b.to_string(), cluster_a.to_string()));
    }

    /// Validates whether a network connection between workloads/clusters is permitted.
    pub fn evaluate_traffic(
        &self,
        src_cluster: &str,
        dst_cluster: &str,
        src_tenant: &str,
        dst_tenant: &str,
        port: u16,
    ) -> Result<(), InfrastructureError> {
        // 1. Check network partition
        let partitions = self.partitioned_clusters.read().unwrap();
        if partitions.contains(&(src_cluster.to_string(), dst_cluster.to_string())) {
            return Err(InfrastructureError::ProviderUnavailable {
                provider: "network-fabric".to_string(),
                reason: format!(
                    "Network partition active between '{}' and '{}'",
                    src_cluster, dst_cluster
                ),
            });
        }

        // 2. Intra-tenant communication is permitted by default within reachable clusters
        if src_tenant == dst_tenant {
            return Ok(());
        }

        // 3. Cross-tenant communication is DEFAULT-DENY
        let rules = self.rules.read().unwrap();
        let is_allowed = rules.values().any(|r| {
            r.source_tenant == src_tenant
                && r.destination_tenant == dst_tenant
                && r.port == port
                && r.allowed
        });

        if is_allowed {
            Ok(())
        } else {
            Err(InfrastructureError::PermissionDenied {
                reason: format!(
                    "Default-deny network policy: cross-tenant traffic from '{}' to '{}:{}' forbidden",
                    src_tenant, dst_tenant, port
                ),
            })
        }
    }
}
