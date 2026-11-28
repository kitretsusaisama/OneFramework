//! 14-state process-local runtime generation lifecycle, commit projection, and lease fencing (P15.1).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use kernel::identity::GenerationId;
use serde::{Deserialize, Serialize};

use super::generation::Generation;
use super::generation_lease::GenerationLease;
use super::generation_registry::GenerationRegistry;

/// 14 explicit lifecycle states for runtime generations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GenerationState {
    Draft,
    Validating,
    Prepared,
    Staged,
    Activating,
    Active,
    Draining,
    Retired,
    Rejected,
    Failed,
    Quarantined,
    Suspended,
    RollbackPending,
    RolledBack,
}

impl GenerationState {
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            GenerationState::Retired
                | GenerationState::Rejected
                | GenerationState::Failed
                | GenerationState::Quarantined
                | GenerationState::RolledBack
        )
    }

    pub fn can_transition_to(&self, target: GenerationState) -> bool {
        if self == &target {
            return true;
        }
        if self.is_terminal() {
            return false;
        }

        match self {
            GenerationState::Draft => matches!(
                target,
                GenerationState::Validating
                    | GenerationState::Rejected
                    | GenerationState::Quarantined
            ),
            GenerationState::Validating => matches!(
                target,
                GenerationState::Prepared
                    | GenerationState::Rejected
                    | GenerationState::Failed
                    | GenerationState::Quarantined
            ),
            GenerationState::Prepared => matches!(
                target,
                GenerationState::Staged
                    | GenerationState::Rejected
                    | GenerationState::Failed
                    | GenerationState::Quarantined
            ),
            GenerationState::Staged => matches!(
                target,
                GenerationState::Activating
                    | GenerationState::Rejected
                    | GenerationState::Suspended
                    | GenerationState::Quarantined
            ),
            GenerationState::Activating => matches!(
                target,
                GenerationState::Active
                    | GenerationState::Failed
                    | GenerationState::RollbackPending
                    | GenerationState::Quarantined
            ),
            GenerationState::Active => matches!(
                target,
                GenerationState::Draining
                    | GenerationState::Suspended
                    | GenerationState::RollbackPending
                    | GenerationState::Quarantined
            ),
            GenerationState::Draining => matches!(
                target,
                GenerationState::Retired
                    | GenerationState::Active // In case of rapid rollback abort
                    | GenerationState::Quarantined
            ),
            GenerationState::RollbackPending => matches!(
                target,
                GenerationState::RolledBack
                    | GenerationState::Active
                    | GenerationState::Quarantined
            ),
            GenerationState::Suspended => matches!(
                target,
                GenerationState::Active | GenerationState::Draining | GenerationState::Quarantined
            ),
            _ => false,
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum GenerationError {
    #[error("Generation '{0}' not found")]
    NotFound(GenerationId),

    #[error("Generation '{0}' is already known and cannot be staged again")]
    DuplicateId(GenerationId),

    #[error("Generation '{0}' is not present in the retired registry")]
    NotRetired(GenerationId),

    #[error("Generation sequence space is exhausted")]
    SequenceExhausted,

    #[error("Generation '{0}' has an activation-set identity mismatch")]
    InvalidManifest(GenerationId),

    #[error("Illegal generation state transition from {from:?} to {to:?} for '{generation_id}'")]
    IllegalTransition {
        generation_id: GenerationId,
        from: GenerationState,
        to: GenerationState,
    },

    #[error("Stale generation candidate sequence {candidate_seq} must strictly exceed active {active_seq}")]
    StaleSequence { candidate_seq: u64, active_seq: u64 },

    #[error("Fencing violation: presented token {presented_token} is stale (authoritative token: {current_token})")]
    FencingViolation {
        presented_token: u64,
        current_token: u64,
    },

    #[error("Generation '{generation_id}' still has {in_flight} active in-flight leases and cannot be retired")]
    StillInUse {
        generation_id: GenerationId,
        in_flight: u64,
    },
}

/// Process-local activation snapshot. This value is not persisted by this type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthoritativeCommitPoint {
    pub active_generation_id: GenerationId,
    pub sequence: u64,
    pub fencing_token: u64,
    pub committed_at_epoch_ms: u64,
}

/// Process-local generation coordinator. The historical
/// `DurableGenerationCoordinator` name is retained as a compatibility alias,
/// but this implementation does not provide disk durability or cross-process
/// fencing. A durable adapter must persist the commit point and staged
/// manifests transactionally before claiming crash-safe activation.
pub struct ProcessLocalGenerationCoordinator {
    registry: Arc<GenerationRegistry>,
    states: RwLock<HashMap<GenerationId, GenerationState>>,
    staged_generations: RwLock<HashMap<GenerationId, Generation>>,
    authoritative_commit: RwLock<AuthoritativeCommitPoint>,
    /// Serializes all control mutations so staging, fencing, registry publish,
    /// commit-point update and lifecycle-state changes cannot interleave.
    operation_lock: Mutex<()>,
}

/// Backwards-compatible name; intentionally not a durability guarantee.
pub type DurableGenerationCoordinator = ProcessLocalGenerationCoordinator;

impl ProcessLocalGenerationCoordinator {
    pub fn new(initial_description: impl Into<String>, now_epoch_ms: u64) -> Self {
        let registry = Arc::new(GenerationRegistry::new(initial_description));
        let active_lease = registry.acquire_lease();
        let active_id = active_lease.generation().generation.id;
        let active_seq = active_lease.sequence();

        let mut states = HashMap::new();
        states.insert(active_id, GenerationState::Active);

        let commit = AuthoritativeCommitPoint {
            active_generation_id: active_id,
            sequence: active_seq,
            fencing_token: 1,
            committed_at_epoch_ms: now_epoch_ms,
        };

        Self {
            registry,
            states: RwLock::new(states),
            staged_generations: RwLock::new(HashMap::new()),
            authoritative_commit: RwLock::new(commit),
            operation_lock: Mutex::new(()),
        }
    }

    /// Returns the authoritative commit point snapshot.
    pub fn get_authoritative_commit(&self) -> AuthoritativeCommitPoint {
        self.authoritative_commit.read().unwrap().clone()
    }

    /// Fetches the state of a specific generation.
    pub fn get_state(&self, id: GenerationId) -> Option<GenerationState> {
        let states = self.states.read().unwrap();
        states.get(&id).copied()
    }

    /// Stages a new candidate generation through Draft -> Validating -> Prepared -> Staged.
    /// Duplicate identities and malformed activation-set bindings are rejected
    /// before either state map is mutated.
    pub fn stage_candidate(&self, candidate: Generation) -> Result<(), GenerationError> {
        let _operation = self.operation_lock.lock().unwrap();
        let active_commit = self.get_authoritative_commit();
        if candidate.sequence <= active_commit.sequence {
            return Err(GenerationError::StaleSequence {
                candidate_seq: candidate.sequence,
                active_seq: active_commit.sequence,
            });
        }
        if candidate.activation_set.generation_id != candidate.id
            || candidate.activation_set.sequence != candidate.sequence
        {
            return Err(GenerationError::InvalidManifest(candidate.id));
        }
        let id = candidate.id;
        let mut states = self.states.write().unwrap();
        if states.contains_key(&id) || self.staged_generations.read().unwrap().contains_key(&id) {
            return Err(GenerationError::DuplicateId(id));
        }
        let mut staged = self.staged_generations.write().unwrap();
        states.insert(id, GenerationState::Draft);
        states.insert(id, GenerationState::Validating);
        states.insert(id, GenerationState::Prepared);
        states.insert(id, GenerationState::Staged);
        staged.insert(id, candidate);
        Ok(())
    }

    /// Commits a staged candidate under a process-local monotonic fence. All
    /// checks happen before the serving registry is changed; after publication,
    /// the local commit projection is updated while the operation lock excludes
    /// other writers. This is not a durable database transaction.
    pub fn commit_activation(
        &self,
        candidate_id: GenerationId,
        presented_fencing_token: u64,
        now_epoch_ms: u64,
    ) -> Result<GenerationLease, GenerationError> {
        let _operation = self.operation_lock.lock().unwrap();
        let current_commit = self.get_authoritative_commit();
        if presented_fencing_token <= current_commit.fencing_token {
            return Err(GenerationError::FencingViolation {
                presented_token: presented_fencing_token,
                current_token: current_commit.fencing_token,
            });
        }

        let candidate = self
            .staged_generations
            .read()
            .unwrap()
            .get(&candidate_id)
            .cloned()
            .ok_or(GenerationError::NotFound(candidate_id))?;
        let current_state = self
            .get_state(candidate_id)
            .ok_or(GenerationError::NotFound(candidate_id))?;
        if !current_state.can_transition_to(GenerationState::Activating) {
            return Err(GenerationError::IllegalTransition {
                generation_id: candidate_id,
                from: current_state,
                to: GenerationState::Activating,
            });
        }
        if candidate.sequence <= current_commit.sequence {
            return Err(GenerationError::StaleSequence {
                candidate_seq: candidate.sequence,
                active_seq: current_commit.sequence,
            });
        }
        if candidate.activation_set.generation_id != candidate.id
            || candidate.activation_set.sequence != candidate.sequence
        {
            return Err(GenerationError::InvalidManifest(candidate_id));
        }

        // Registry publication is the only serving-plane commit point in this
        // process. Its own lock serializes validation, swap and first lease.
        let lease = self.registry.promote_generation(candidate).map_err(|_| {
            GenerationError::StaleSequence {
                candidate_seq: 0,
                active_seq: current_commit.sequence,
            }
        })?;

        let new_commit = AuthoritativeCommitPoint {
            active_generation_id: lease.generation().generation.id,
            sequence: lease.sequence(),
            fencing_token: presented_fencing_token,
            committed_at_epoch_ms: now_epoch_ms,
        };
        *self.authoritative_commit.write().unwrap() = new_commit;

        {
            let mut states = self.states.write().unwrap();
            states.insert(candidate_id, GenerationState::Activating);
            states.insert(candidate_id, GenerationState::Active);
            states.insert(
                current_commit.active_generation_id,
                GenerationState::Draining,
            );
        }
        self.staged_generations
            .write()
            .unwrap()
            .remove(&candidate_id);
        Ok(lease)
    }

    /// Retires exactly the requested draining generation, and only after its
    /// own leases reach zero. Other drained generations are not pruned as a
    /// side effect.
    pub fn retire_generation(&self, id: GenerationId) -> Result<(), GenerationError> {
        let _operation = self.operation_lock.lock().unwrap();
        let current_state = self.get_state(id).ok_or(GenerationError::NotFound(id))?;
        if current_state != GenerationState::Draining {
            return Err(GenerationError::IllegalTransition {
                generation_id: id,
                from: current_state,
                to: GenerationState::Retired,
            });
        }
        let Some(in_flight) = self.registry.retired_in_flight(id) else {
            return Err(GenerationError::NotRetired(id));
        };
        if in_flight != 0 {
            return Err(GenerationError::StillInUse {
                generation_id: id,
                in_flight,
            });
        }
        self.registry
            .retire_specific(id)
            .map_err(|_| GenerationError::NotRetired(id))?;
        self.states
            .write()
            .unwrap()
            .insert(id, GenerationState::Retired);
        Ok(())
    }

    /// Explicitly prunes every drained generation and reconciles the lifecycle
    /// state for every exact ID returned by the registry.
    pub fn prune_drained_generations(&self) -> Vec<GenerationId> {
        let _operation = self.operation_lock.lock().unwrap();
        let removed = self.registry.prune_drained_ids();
        let mut states = self.states.write().unwrap();
        for id in &removed {
            if states.get(id) == Some(&GenerationState::Draining) {
                states.insert(*id, GenerationState::Retired);
            }
        }
        removed
    }

    /// Rolls back by publishing a NEW generation identity and sequence carrying
    /// the target's older activation set and behaviour. Rollback is not a rewind.
    pub fn rollback_to(
        &self,
        target_generation: Generation,
        presented_fencing_token: u64,
        now_epoch_ms: u64,
    ) -> Result<GenerationLease, GenerationError> {
        let _operation = self.operation_lock.lock().unwrap();
        let current_commit = self.get_authoritative_commit();
        if presented_fencing_token <= current_commit.fencing_token {
            return Err(GenerationError::FencingViolation {
                presented_token: presented_fencing_token,
                current_token: current_commit.fencing_token,
            });
        }

        let rollback_sequence = current_commit
            .sequence
            .checked_add(1)
            .ok_or(GenerationError::SequenceExhausted)?;
        let mut rollback_generation = target_generation;
        rollback_generation.id = GenerationId::new();
        rollback_generation.sequence = rollback_sequence;
        rollback_generation.description = format!(
            "rollback activation derived from {} at sequence {}",
            current_commit.active_generation_id, current_commit.sequence
        );
        rollback_generation.activation_set.generation_id = rollback_generation.id;
        rollback_generation.activation_set.sequence = rollback_sequence;
        rollback_generation.activation_set.recompute_digest();
        let rollback_id = rollback_generation.id;

        let lease = self
            .registry
            .promote_generation(rollback_generation)
            .map_err(|_| GenerationError::StaleSequence {
                candidate_seq: rollback_sequence,
                active_seq: current_commit.sequence,
            })?;

        *self.authoritative_commit.write().unwrap() = AuthoritativeCommitPoint {
            active_generation_id: lease.generation().generation.id,
            sequence: lease.sequence(),
            fencing_token: presented_fencing_token,
            committed_at_epoch_ms: now_epoch_ms,
        };
        let mut states = self.states.write().unwrap();
        states.insert(
            current_commit.active_generation_id,
            GenerationState::Draining,
        );
        states.insert(rollback_id, GenerationState::Active);
        Ok(lease)
    }

    /// Acquires an active generational lease for an incoming request.
    pub fn acquire_lease(&self) -> GenerationLease {
        self.registry.acquire_lease()
    }
}
