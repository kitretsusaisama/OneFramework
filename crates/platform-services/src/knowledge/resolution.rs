//! Entity Resolution, Conflict Detection, and Reversible Reconciliation (P17.8).

use crate::knowledge::graph::KnowledgeEntity;
use kernel::data::{DataError, DataValue, SemanticEntityId};
use serde::{Deserialize, Serialize};

/// Conflict record when merging two entities with conflicting scalar attributes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConflictRecord {
    pub property_name: String,
    pub original_value: DataValue,
    pub candidate_value: DataValue,
    pub requires_manual_review: bool,
}

/// The result of an entity resolution merge operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityMergeResult {
    pub merged_entity: KnowledgeEntity,
    pub confidence_score: f64,
    pub conflicts: Vec<ConflictRecord>,
    pub is_reversible: bool,
}

/// Entity resolution engine performing deterministic and probabilistic entity reconciliation.
pub struct EntityResolutionEngine {
    pub confidence_threshold: f64,
}

impl EntityResolutionEngine {
    pub fn new(confidence_threshold: f64) -> Self {
        Self {
            confidence_threshold,
        }
    }

    /// Calculate a match score between two knowledge entities based on property overlap.
    pub fn calculate_match_score(&self, a: &KnowledgeEntity, b: &KnowledgeEntity) -> f64 {
        if a.entity_type != b.entity_type {
            return 0.0;
        }

        let mut matches = 0usize;
        let mut total_compared = 0usize;

        for (key, val_a) in &a.properties {
            if let Some(val_b) = b.properties.get(key) {
                total_compared += 1;
                if val_a == val_b {
                    matches += 1;
                }
            }
        }

        if total_compared == 0 {
            0.0
        } else {
            matches as f64 / total_compared as f64
        }
    }

    /// Reconcile and merge two entities if confidence exceeds the configured threshold.
    pub fn reconcile_and_merge(
        &self,
        a: &KnowledgeEntity,
        b: &KnowledgeEntity,
    ) -> Result<EntityMergeResult, DataError> {
        let confidence = self.calculate_match_score(a, b);
        if confidence < self.confidence_threshold {
            return Err(DataError::QualityCheckFailed(format!(
                "Entity resolution match score {:.2} is below required threshold {:.2}",
                confidence, self.confidence_threshold
            )));
        }

        let mut merged_props = a.properties.clone();
        let mut conflicts = Vec::new();

        for (key, val_b) in &b.properties {
            if let Some(val_a) = a.properties.get(key) {
                if val_a != val_b {
                    conflicts.push(ConflictRecord {
                        property_name: key.clone(),
                        original_value: val_a.clone(),
                        candidate_value: val_b.clone(),
                        requires_manual_review: true,
                    });
                }
            } else {
                merged_props.insert(key.clone(), val_b.clone());
            }
        }

        // Higher classification takes precedence
        let final_classification = a.classification.max(b.classification);

        let merged = KnowledgeEntity {
            id: SemanticEntityId::new(format!("{}-merged-{}", a.id, b.id))
                .map_err(DataError::InvalidIdentifier)?,
            entity_type: a.entity_type.clone(),
            properties: merged_props,
            classification: final_classification,
            tenant_id: a.tenant_id.clone(),
        };

        Ok(EntityMergeResult {
            merged_entity: merged,
            confidence_score: confidence,
            conflicts,
            is_reversible: true,
        })
    }
}

impl Default for EntityResolutionEngine {
    fn default() -> Self {
        Self::new(0.80)
    }
}
