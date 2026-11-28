//! Governed Data Lifecycle, Legal Hold, and Multi-Target Deletion Propagation (P17.15).

use kernel::data::DataError;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Managed target store that may hold replicated or indexed copies of data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GovernedStoreTarget {
    PrimaryDatabase,
    SearchIndex,
    VectorStore,
    GraphProjection,
    QueryCache,
}

/// A legal hold preventing records or datasets from being pruned or deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegalHold {
    pub hold_id: String,
    pub target_resource: String,
    pub reason: String,
    pub active: bool,
}

/// Coordinator orchestrating complete multi-target deletion while respecting legal holds.
pub struct DeletionPropagationCoordinator {
    legal_holds: HashMap<String, LegalHold>,
    deleted_records_by_store: HashMap<GovernedStoreTarget, HashSet<String>>,
}

impl DeletionPropagationCoordinator {
    pub fn new() -> Self {
        Self {
            legal_holds: HashMap::new(),
            deleted_records_by_store: HashMap::new(),
        }
    }

    pub fn apply_legal_hold(&mut self, hold: LegalHold) {
        self.legal_holds.insert(hold.target_resource.clone(), hold);
    }

    pub fn release_legal_hold(&mut self, resource: &str) {
        if let Some(hold) = self.legal_holds.get_mut(resource) {
            hold.active = false;
        }
    }

    /// Propagate a deletion across all governed storage systems.
    /// Invariant: If an active legal hold exists, deletion is strictly prohibited and fails closed.
    pub fn propagate_deletion(
        &mut self,
        resource: &str,
        targets: &[GovernedStoreTarget],
    ) -> Result<usize, DataError> {
        if let Some(hold) = self.legal_holds.get(resource) {
            if hold.active {
                return Err(DataError::ContractViolation(format!(
                    "Deletion blocked: Resource '{}' is under active legal hold '{}' ({})",
                    resource, hold.hold_id, hold.reason
                )));
            }
        }

        let mut propagated_count = 0;
        for target in targets {
            let store = self.deleted_records_by_store.entry(*target).or_default();
            store.insert(resource.to_string());
            propagated_count += 1;
        }

        Ok(propagated_count)
    }

    pub fn is_deleted_in_store(&self, target: &GovernedStoreTarget, resource: &str) -> bool {
        self.deleted_records_by_store
            .get(target)
            .map(|set| set.contains(resource))
            .unwrap_or(false)
    }
}

impl Default for DeletionPropagationCoordinator {
    fn default() -> Self {
        Self::new()
    }
}
