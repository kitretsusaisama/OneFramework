//! Generation lease ensuring in-flight operations finish on the generation they started on.

use super::activation_set::ActivationSet;
use super::behaviour::ResolvedBehaviour;
use super::generation::ActiveGeneration;
use std::sync::Arc;

/// RAII lease guard pinning a generation for an in-flight operation.
pub struct GenerationLease {
    generation: Arc<ActiveGeneration>,
    partition: usize,
}

impl GenerationLease {
    pub fn new(generation: Arc<ActiveGeneration>) -> Self {
        Self::with_partition(generation, 0)
    }

    pub fn with_partition(generation: Arc<ActiveGeneration>, partition: usize) -> Self {
        generation.acquire_partitioned_lease(partition);
        Self {
            generation,
            partition,
        }
    }

    pub fn generation(&self) -> &ActiveGeneration {
        &self.generation
    }

    pub fn activation_set(&self) -> &ActivationSet {
        &self.generation.generation.activation_set
    }

    pub fn behaviour(&self) -> Option<&ResolvedBehaviour> {
        self.generation.behaviour()
    }

    pub fn sequence(&self) -> u64 {
        self.generation.generation.sequence
    }
}

impl std::fmt::Debug for GenerationLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GenerationLease")
            .field("sequence", &self.sequence())
            .field("partition", &self.partition)
            .finish()
    }
}

impl Drop for GenerationLease {
    fn drop(&mut self) {
        self.generation.release_partitioned_lease(self.partition);
    }
}
