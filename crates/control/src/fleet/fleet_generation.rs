//! Fleet-wide runtime generation promotion, drain tracking, and monotonic sequence guards (P10.8).

use super::generation_convergence::{ConvergenceStatus, GenerationConvergence};
use super::node_registry::NodeRegistry;
use crate::regions::command::RegionEpoch;
use kernel::identity::{EnvironmentId, GenerationId, RegionId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use thiserror::Error;
use time::OffsetDateTime;

/// Errors arising during fleet generation coordination.
#[derive(Debug, Error, PartialEq, Eq, Clone)]
pub enum FleetGenerationError {
    #[error("Candidate generation sequence {candidate_seq} is not ahead of active sequence {active_seq}")]
    StaleGenerationPromotion { candidate_seq: u64, active_seq: u64 },

    #[error("Environment '{0}' is not registered in generation coordinator")]
    EnvironmentNotFound(EnvironmentId),

    #[error(
        "Active leases remain on retired generation {generation_id}: {active_leases} in flight"
    )]
    ActiveLeasesRemain {
        generation_id: GenerationId,
        active_leases: usize,
    },

    #[error("Storage error: {0}")]
    Storage(String),
}

/// Generation status for a managed deployment environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentGenerationState {
    pub environment_id: EnvironmentId,
    pub region: RegionId,
    pub active_generation: GenerationId,
    pub active_sequence: u64,
    pub candidate_generation: Option<GenerationId>,
    pub candidate_sequence: Option<u64>,
    pub epoch: RegionEpoch,
    pub in_flight_leases: usize,
    pub updated_at: OffsetDateTime,
}

/// Coordinator for global runtime generation promotions across fleets and environments.
#[derive(Debug, Default, Clone)]
pub struct FleetGenerationCoordinator {
    environments: Arc<RwLock<HashMap<EnvironmentId, EnvironmentGenerationState>>>,
}

impl FleetGenerationCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an environment with an initial active generation.
    pub fn register_environment(
        &self,
        environment_id: EnvironmentId,
        region: RegionId,
        initial_generation: GenerationId,
        initial_sequence: u64,
        epoch: RegionEpoch,
    ) -> Result<(), FleetGenerationError> {
        let now = OffsetDateTime::now_utc();
        let state = EnvironmentGenerationState {
            environment_id,
            region,
            active_generation: initial_generation,
            active_sequence: initial_sequence,
            candidate_generation: None,
            candidate_sequence: None,
            epoch,
            in_flight_leases: 0,
            updated_at: now,
        };

        let mut lock = self
            .environments
            .write()
            .map_err(|e| FleetGenerationError::Storage(e.to_string()))?;
        lock.insert(environment_id, state);
        Ok(())
    }

    /// Proposes a new candidate generation, verifying monotonic sequence progression.
    pub fn propose_candidate(
        &self,
        environment_id: &EnvironmentId,
        candidate_generation: GenerationId,
        candidate_sequence: u64,
    ) -> Result<(), FleetGenerationError> {
        let mut lock = self
            .environments
            .write()
            .map_err(|e| FleetGenerationError::Storage(e.to_string()))?;
        let state = lock
            .get_mut(environment_id)
            .ok_or_else(|| FleetGenerationError::EnvironmentNotFound(*environment_id))?;

        if candidate_sequence <= state.active_sequence {
            return Err(FleetGenerationError::StaleGenerationPromotion {
                candidate_seq: candidate_sequence,
                active_seq: state.active_sequence,
            });
        }

        state.candidate_generation = Some(candidate_generation);
        state.candidate_sequence = Some(candidate_sequence);
        state.updated_at = OffsetDateTime::now_utc();
        Ok(())
    }

    /// Promotes the candidate generation to active once node rollout completes.
    pub fn promote_active(
        &self,
        environment_id: &EnvironmentId,
    ) -> Result<GenerationId, FleetGenerationError> {
        let mut lock = self
            .environments
            .write()
            .map_err(|e| FleetGenerationError::Storage(e.to_string()))?;
        let state = lock
            .get_mut(environment_id)
            .ok_or_else(|| FleetGenerationError::EnvironmentNotFound(*environment_id))?;

        let candidate = state.candidate_generation.take().ok_or_else(|| {
            FleetGenerationError::Storage("No candidate generation proposed for promotion".into())
        })?;
        let candidate_seq = state
            .candidate_sequence
            .take()
            .unwrap_or(state.active_sequence + 1);

        state.active_generation = candidate;
        state.active_sequence = candidate_seq;
        state.updated_at = OffsetDateTime::now_utc();

        Ok(candidate)
    }

    /// Records active in-flight leases on the retiring generation.
    pub fn update_lease_count(
        &self,
        environment_id: &EnvironmentId,
        count: usize,
    ) -> Result<(), FleetGenerationError> {
        let mut lock = self
            .environments
            .write()
            .map_err(|e| FleetGenerationError::Storage(e.to_string()))?;
        let state = lock
            .get_mut(environment_id)
            .ok_or_else(|| FleetGenerationError::EnvironmentNotFound(*environment_id))?;
        state.in_flight_leases = count;
        state.updated_at = OffsetDateTime::now_utc();
        Ok(())
    }

    /// Verifies fleet node convergence for a target generation.
    pub fn check_node_convergence(
        &self,
        registry: &NodeRegistry,
        target_generation: GenerationId,
    ) -> ConvergenceStatus {
        GenerationConvergence::check(registry, target_generation)
    }
}
