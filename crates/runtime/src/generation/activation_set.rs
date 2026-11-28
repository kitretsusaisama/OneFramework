//! Atomic set of components, routes, and capabilities activated for a generation (KDEF).

use super::resource_graph::ResourceGraph;
use kernel::digest::ContentDigest;
use kernel::error::AppError;
use kernel::identity::GenerationId;
use kernel::version::{AuthorizationRevision, ConfigRevision, FeatureRevision, SemVer};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The atomic set of components, routes, policies, and configuration activated for a generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivationSet {
    pub generation_id: GenerationId,
    pub sequence: u64,
    pub schema_version: SemVer,
    pub set_digest: ContentDigest,

    // Subsystem revisions
    pub config_revision: ConfigRevision,
    pub feature_revision: FeatureRevision,
    pub policy_revision: AuthorizationRevision,

    // Deployed identifiers
    pub components: BTreeSet<String>,
    pub routes: BTreeSet<String>,
}

impl ActivationSet {
    pub fn new(generation_id: GenerationId, sequence: u64) -> Self {
        let set_digest = ContentDigest::of_bytes(format!("kdef.activation/{sequence}").as_bytes());
        Self {
            generation_id,
            sequence,
            schema_version: SemVer::new(1, 0, 0),
            set_digest,
            config_revision: ConfigRevision::new(1),
            feature_revision: FeatureRevision::new(1),
            policy_revision: AuthorizationRevision::new(1),
            components: BTreeSet::new(),
            routes: BTreeSet::new(),
        }
    }

    pub fn with_revisions(
        mut self,
        config: ConfigRevision,
        feature: FeatureRevision,
        policy: AuthorizationRevision,
    ) -> Self {
        self.config_revision = config;
        self.feature_revision = feature;
        self.policy_revision = policy;
        self.recompute_digest();
        self
    }

    /// Enriches the activation set with a validated acyclic ResourceGraph.
    pub fn with_resource_graph(mut self, graph: &ResourceGraph) -> Result<Self, AppError> {
        let graph_digest = graph.compute_composite_digest()?;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(self.set_digest.as_bytes());
        bytes.extend_from_slice(graph_digest.as_bytes());
        self.set_digest = ContentDigest::of_bytes(&bytes);
        Ok(self)
    }

    pub fn add_component(&mut self, component: impl Into<String>) {
        self.components.insert(component.into());
        self.recompute_digest();
    }

    pub fn add_route(&mut self, route: impl Into<String>) {
        self.routes.insert(route.into());
        self.recompute_digest();
    }

    pub fn contains_route(&self, route: &str) -> bool {
        self.routes.contains(route)
    }

    pub fn recompute_digest(&mut self) {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(self.generation_id.as_uuid().as_bytes());
        bytes.extend_from_slice(&self.sequence.to_be_bytes());
        bytes.extend_from_slice(self.config_revision.to_string().as_bytes());
        bytes.extend_from_slice(self.feature_revision.to_string().as_bytes());
        bytes.extend_from_slice(self.policy_revision.to_string().as_bytes());
        for c in &self.components {
            bytes.extend_from_slice(c.as_bytes());
        }
        for r in &self.routes {
            bytes.extend_from_slice(r.as_bytes());
        }
        self.set_digest = ContentDigest::of_bytes(&bytes);
    }
}
