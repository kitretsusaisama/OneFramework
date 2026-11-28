//! Tracks active generations and manages promotion and retirement.
//!
//! Publication, sequence validation, lease registration and retirement are
//! serialized by one registry mutex.  The lease counter itself remains
//! partitioned/atomic for the hot path, but the first increment is performed
//! while the registry lock is held.  This closes the clone-before-increment
//! race where a just-retired generation could be pruned before its first lease
//! became visible.

use super::generation::{ActiveGeneration, Generation};
use super::generation_lease::GenerationLease;
use kernel::error::AppError;
use kernel::identity::GenerationId;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

struct RegistryState {
    current: Arc<ActiveGeneration>,
    retired: Vec<Arc<ActiveGeneration>>,
    max_sequence: u64,
    publications: u64,
    /// IDs are never reusable during this registry's lifetime, even after the
    /// retired entry has been pruned. Durable deployments must persist this
    /// identity history in their activation authority.
    seen_ids: HashSet<GenerationId>,
}

/// Thread-safe generation registry governing active generations.
///
/// This is a process-local serving registry. It is deliberately not described
/// as durable: restart recovery and cross-process fencing belong to the
/// persistent activation authority above this data-plane primitive.
pub struct GenerationRegistry {
    state: Mutex<RegistryState>,
}

impl GenerationRegistry {
    pub fn new(initial_description: impl Into<String>) -> Self {
        Self::from_generation(Generation::new(1, initial_description))
    }

    pub fn from_generation(initial: Generation) -> Self {
        let seq = initial.sequence;
        let id = initial.id;
        let active = Arc::new(ActiveGeneration::new(initial));
        let mut seen_ids = HashSet::new();
        seen_ids.insert(id);
        Self {
            state: Mutex::new(RegistryState {
                current: active,
                retired: Vec::new(),
                max_sequence: seq,
                publications: 0,
                seen_ids,
            }),
        }
    }

    /// Acquires a lease on the current generation. The counter increment occurs
    /// before releasing the registry lock, so a concurrent promotion cannot
    /// move and prune this generation between pointer pinning and lease count.
    pub fn acquire_lease(&self) -> GenerationLease {
        let state = self.state.lock().unwrap();
        GenerationLease::new(Arc::clone(&state.current))
    }

    pub fn current_sequence(&self) -> u64 {
        self.state.lock().unwrap().current.generation.sequence
    }

    pub fn current_id(&self) -> GenerationId {
        self.state.lock().unwrap().current.generation.id
    }

    /// In-flight leases on the active generation, observed without acquiring.
    pub fn in_flight(&self) -> u64 {
        self.state.lock().unwrap().current.in_flight_count()
    }

    /// Number of successful promotions since boot. Process-local diagnostic
    /// only; it is not an exactly-once proof across process restarts.
    pub fn publication_count(&self) -> u64 {
        self.state.lock().unwrap().publications
    }

    /// Promotes a new generation to become active.
    pub fn promote(&self, description: impl Into<String>) -> Result<GenerationLease, AppError> {
        let mut state = self.state.lock().unwrap();
        let next_seq = state
            .max_sequence
            .checked_add(1)
            .ok_or_else(|| AppError::conflict("ERR_GENERATION_SEQUENCE_EXHAUSTED"))?;
        let candidate = Generation::new(next_seq, description);
        Self::publish_locked(&mut state, candidate)
    }

    /// Promotes a fully-resolved generation (with behaviour) to become active.
    ///
    /// Validation, identity uniqueness, monotonic sequence enforcement, pointer
    /// publication and the new generation's first lease are one serialized
    /// operation. A rejected candidate leaves every registry field unchanged.
    pub fn promote_generation(&self, candidate: Generation) -> Result<GenerationLease, AppError> {
        let mut state = self.state.lock().unwrap();
        Self::validate_candidate(&state, &candidate)?;
        Self::publish_locked(&mut state, candidate)
    }

    fn validate_candidate(state: &RegistryState, candidate: &Generation) -> Result<(), AppError> {
        if candidate.sequence <= state.max_sequence {
            return Err(AppError::conflict(format!(
                "ERR_STALE_GENERATION: candidate sequence {} must exceed active/high-water {}",
                candidate.sequence, state.max_sequence
            )));
        }
        if state.seen_ids.contains(&candidate.id) {
            return Err(AppError::conflict(format!(
                "ERR_GENERATION_ID_REUSE: generation ID {} has already been used",
                candidate.id
            )));
        }
        if candidate.activation_set.generation_id != candidate.id
            || candidate.activation_set.sequence != candidate.sequence
        {
            return Err(AppError::conflict(
                "ERR_GENERATION_MANIFEST_IDENTITY_MISMATCH: activation set identity does not match generation",
            ));
        }
        Ok(())
    }

    fn publish_locked(
        state: &mut RegistryState,
        candidate: Generation,
    ) -> Result<GenerationLease, AppError> {
        // `promote()` constructs a matching activation set; still run the
        // identity check here so every publication path shares the invariant.
        if candidate.activation_set.generation_id != candidate.id
            || candidate.activation_set.sequence != candidate.sequence
        {
            return Err(AppError::conflict(
                "ERR_GENERATION_MANIFEST_IDENTITY_MISMATCH: activation set identity does not match generation",
            ));
        }
        if candidate.sequence <= state.max_sequence {
            return Err(AppError::conflict(format!(
                "ERR_STALE_GENERATION: candidate sequence {} must exceed active/high-water {}",
                candidate.sequence, state.max_sequence
            )));
        }
        if state.seen_ids.contains(&candidate.id) {
            return Err(AppError::conflict(format!(
                "ERR_GENERATION_ID_REUSE: generation ID {} has already been used",
                candidate.id
            )));
        }

        let active = Arc::new(ActiveGeneration::new(candidate));
        let previous = std::mem::replace(&mut state.current, Arc::clone(&active));
        state.retired.push(previous);
        state.max_sequence = active.generation.sequence;
        state.seen_ids.insert(active.generation.id);
        state.publications = state.publications.saturating_add(1);

        // Register the publisher's lease before releasing the state lock. A
        // second publisher can therefore not prune the generation in between.
        Ok(GenerationLease::new(active))
    }

    /// Drops all retired generations whose in-flight leases have fully drained.
    /// Returns the exact identities removed so lifecycle owners can reconcile
    /// their state machines instead of silently leaving `Draining` records.
    pub fn prune_drained_ids(&self) -> Vec<GenerationId> {
        let mut state = self.state.lock().unwrap();
        let mut removed = Vec::new();
        state.retired.retain(|generation| {
            if generation.in_flight_count() == 0 {
                removed.push(generation.generation.id);
                false
            } else {
                true
            }
        });
        removed
    }

    pub fn prune_drained(&self) -> usize {
        self.prune_drained_ids().len()
    }

    /// Removes exactly one retired generation. It is never a registry-wide
    /// prune, and refuses to discard a generation that still has live leases.
    pub fn retire_specific(&self, id: GenerationId) -> Result<(), AppError> {
        let mut state = self.state.lock().unwrap();
        let Some(index) = state
            .retired
            .iter()
            .position(|generation| generation.generation.id == id)
        else {
            return Err(AppError::conflict(format!(
                "ERR_RETIRED_GENERATION_NOT_FOUND: {id}"
            )));
        };
        let in_flight = state.retired[index].in_flight_count();
        if in_flight != 0 {
            return Err(AppError::conflict(format!(
                "ERR_GENERATION_STILL_IN_USE: {id} has {in_flight} live lease(s)"
            )));
        }
        state.retired.remove(index);
        Ok(())
    }

    pub fn retired_in_flight(&self, id: GenerationId) -> Option<u64> {
        self.state
            .lock()
            .unwrap()
            .retired
            .iter()
            .find(|generation| generation.generation.id == id)
            .map(|generation| generation.in_flight_count())
    }

    /// Retired generations still holding in-flight work.
    pub fn draining(&self) -> Vec<u64> {
        self.state
            .lock()
            .unwrap()
            .retired
            .iter()
            .filter(|generation| generation.in_flight_count() > 0)
            .map(|generation| generation.generation.sequence)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn candidate_validation_and_publication_are_one_serialized_operation() {
        let registry = Arc::new(GenerationRegistry::new("initial"));
        let first = Generation::new(2, "first candidate");
        let second = Generation::new(2, "second candidate");
        let barrier = Arc::new(std::sync::Barrier::new(3));

        let workers: Vec<_> = [first, second]
            .into_iter()
            .map(|candidate| {
                let registry = Arc::clone(&registry);
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    registry
                        .promote_generation(candidate)
                        .map(|lease| lease.sequence())
                })
            })
            .collect();
        barrier.wait();
        let results: Vec<_> = workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect();
        let successes = results.iter().filter(|result| result.is_ok()).count();
        assert_eq!(
            successes, 1,
            "only one concurrently competing candidate may publish"
        );
        assert_eq!(registry.publication_count(), 1);
    }

    #[test]
    fn candidate_id_cannot_be_reused_after_its_retired_entry_is_pruned() {
        let registry = GenerationRegistry::new("initial");
        let candidate = Generation::new(2, "candidate");
        let id = candidate.id;
        let lease = registry.promote_generation(candidate.clone()).unwrap();
        drop(lease);
        assert_eq!(registry.prune_drained(), 1);

        let reused = Generation {
            id,
            sequence: 3,
            description: "reused identity".into(),
            activation_set: super::super::activation_set::ActivationSet::new(id, 3),
            behaviour: None,
        };
        assert!(registry.promote_generation(reused).is_err());
        assert_eq!(registry.current_sequence(), 2);
    }

    #[test]
    fn mismatched_activation_set_identity_is_rejected() {
        let registry = GenerationRegistry::new("initial");
        let mut candidate = Generation::new(2, "candidate");
        candidate.activation_set.sequence = 9;
        assert!(registry.promote_generation(candidate).is_err());
        assert_eq!(registry.current_sequence(), 1);
        assert_eq!(registry.publication_count(), 0);
    }

    #[test]
    fn a_lease_acquired_before_promotion_prevents_retirement() {
        let registry = GenerationRegistry::new("initial");
        let old = registry.acquire_lease();
        let old_id = old.generation().generation.id;
        let new_lease = registry.promote("next").unwrap();
        assert_eq!(registry.retired_in_flight(old_id), Some(1));
        assert!(registry.retire_specific(old_id).is_err());
        drop(old);
        registry.retire_specific(old_id).unwrap();
        assert_eq!(registry.prune_drained(), 0);
        drop(new_lease);
    }
}
