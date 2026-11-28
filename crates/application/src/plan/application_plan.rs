//! Immutable compiled application plan.

use super::route_table::PlannedRoute;
use super::service_graph::ServiceGraph;
use kernel::digest::{CanonicalSerialize, ContentDigest};
use kernel::error::AppError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplicationPlan {
    pub application_name: String,
    pub version: String,
    pub active_modules: Vec<String>,
    pub routes: Vec<PlannedRoute>,
    pub service_graph: ServiceGraph,
}

impl ApplicationPlan {
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            application_name: name.into(),
            version: version.into(),
            active_modules: Vec::new(),
            routes: Vec::new(),
            service_graph: ServiceGraph::new(),
        }
    }

    pub fn add_module(&mut self, module_name: impl Into<String>) {
        self.active_modules.push(module_name.into());
    }

    pub fn add_route(&mut self, route: PlannedRoute) {
        self.routes.push(route);
    }

    /// Computes the deterministic content digest of this application plan.
    pub fn digest(&self) -> Result<ContentDigest, AppError> {
        self.canonical_digest()
    }
}

impl CanonicalSerialize for ApplicationPlan {
    fn to_canonical_bytes(&self) -> Result<Vec<u8>, AppError> {
        serde_json::to_vec(self)
            .map_err(|e| AppError::validation(format!("Failed to serialize ApplicationPlan: {e}")))
    }
}
