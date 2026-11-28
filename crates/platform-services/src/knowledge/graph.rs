//! Enterprise Knowledge Graph, Entity Modeling, and Bounded Traversals (P17.7).

use kernel::data::{DataClassification, DataValue, SemanticEntityId};
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// A semantic entity in the enterprise knowledge graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnowledgeEntity {
    pub id: SemanticEntityId,
    pub entity_type: String,
    pub properties: BTreeMap<String, DataValue>,
    pub classification: DataClassification,
    pub tenant_id: Option<TenantId>,
}

impl KnowledgeEntity {
    pub fn new(id: SemanticEntityId, entity_type: impl Into<String>) -> Self {
        Self {
            id,
            entity_type: entity_type.into(),
            properties: BTreeMap::new(),
            classification: DataClassification::Internal,
            tenant_id: None,
        }
    }

    pub fn with_property(mut self, key: impl Into<String>, val: DataValue) -> Self {
        self.properties.insert(key.into(), val);
        self
    }

    pub fn with_classification(mut self, classification: DataClassification) -> Self {
        self.classification = classification;
        self
    }

    pub fn with_tenant(mut self, tenant_id: TenantId) -> Self {
        self.tenant_id = Some(tenant_id);
        self
    }
}

/// A directed edge connecting two entities in the knowledge graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnowledgeEdge {
    pub source_id: SemanticEntityId,
    pub relation: String,
    pub target_id: SemanticEntityId,
    pub properties: BTreeMap<String, DataValue>,
    pub temporal_valid_from: Option<u64>,
    pub temporal_valid_to: Option<u64>,
    pub provenance: String,
}

impl KnowledgeEdge {
    pub fn new(
        source_id: SemanticEntityId,
        relation: impl Into<String>,
        target_id: SemanticEntityId,
    ) -> Self {
        Self {
            source_id,
            relation: relation.into(),
            target_id,
            properties: BTreeMap::new(),
            temporal_valid_from: None,
            temporal_valid_to: None,
            provenance: "system".to_string(),
        }
    }

    pub fn with_provenance(mut self, prov: impl Into<String>) -> Self {
        self.provenance = prov.into();
        self
    }
}

/// Enterprise Knowledge Graph store with bounded traversal and tenant security pruning.
pub struct EnterpriseKnowledgeGraph {
    entities: HashMap<SemanticEntityId, KnowledgeEntity>,
    edges: Vec<KnowledgeEdge>,
}

impl EnterpriseKnowledgeGraph {
    pub fn new() -> Self {
        Self {
            entities: HashMap::new(),
            edges: Vec::new(),
        }
    }

    pub fn add_entity(&mut self, entity: KnowledgeEntity) {
        self.entities.insert(entity.id.clone(), entity);
    }

    pub fn add_edge(&mut self, edge: KnowledgeEdge) {
        self.edges.push(edge);
    }

    /// Retrieve an entity only if tenant authorization permits.
    pub fn get_entity(
        &self,
        id: &SemanticEntityId,
        tenant_id: Option<&TenantId>,
    ) -> Option<&KnowledgeEntity> {
        self.entities
            .get(id)
            .filter(|e| self.is_accessible(e, tenant_id))
    }

    /// Perform a bounded depth-first graph traversal, pruning unauthorized nodes.
    /// Invariant: Does not reveal the existence of restricted entities.
    pub fn traverse(
        &self,
        start_id: &SemanticEntityId,
        max_depth: usize,
        tenant_id: Option<&TenantId>,
    ) -> Vec<&KnowledgeEntity> {
        let mut visited = HashSet::new();
        let mut results = Vec::new();

        self.traverse_internal(
            start_id,
            0,
            max_depth,
            tenant_id,
            &mut visited,
            &mut results,
        );
        results
    }

    fn traverse_internal<'a>(
        &'a self,
        current_id: &SemanticEntityId,
        depth: usize,
        max_depth: usize,
        tenant_id: Option<&TenantId>,
        visited: &mut HashSet<SemanticEntityId>,
        results: &mut Vec<&'a KnowledgeEntity>,
    ) {
        if depth > max_depth || !visited.insert(current_id.clone()) {
            return;
        }

        if let Some(entity) = self.entities.get(current_id) {
            // Prune node if caller has no entitlement
            if !self.is_accessible(entity, tenant_id) {
                return;
            }

            results.push(entity);

            // Explore outward edges
            for edge in &self.edges {
                if &edge.source_id == current_id {
                    self.traverse_internal(
                        &edge.target_id,
                        depth + 1,
                        max_depth,
                        tenant_id,
                        visited,
                        results,
                    );
                }
            }
        }
    }

    fn is_accessible(&self, entity: &KnowledgeEntity, caller_tenant: Option<&TenantId>) -> bool {
        match (caller_tenant, &entity.tenant_id) {
            (Some(c_tenant), Some(e_tenant)) => c_tenant == e_tenant,
            (Some(_), None) => true, // Shared entity
            (None, _) => true,       // System superuser
        }
    }
}

impl Default for EnterpriseKnowledgeGraph {
    fn default() -> Self {
        Self::new()
    }
}
