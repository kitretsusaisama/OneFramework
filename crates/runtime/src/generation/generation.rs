//! Immutable runtime generation lifecycle with lock-free partitioned lease tracking.

use super::activation_set::ActivationSet;
use super::behaviour::ResolvedBehaviour;
use kernel::digest::ContentDigest;
use kernel::identity::GenerationId;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// An immutable runtime generation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Generation {
    pub id: GenerationId,
    pub sequence: u64,
    pub description: String,
    pub activation_set: ActivationSet,
    /// Resolved behaviour pinned with this generation (Wave 3, design 1).
    /// Not part of the wire identity; derived from the activation set at publish.
    #[serde(skip)]
    pub behaviour: Option<Arc<ResolvedBehaviour>>,
}

impl Generation {
    pub fn new(sequence: u64, description: impl Into<String>) -> Self {
        let id = GenerationId::new();
        let activation_set = ActivationSet::new(id, sequence);
        Self {
            id,
            sequence,
            description: description.into(),
            activation_set,
            behaviour: None,
        }
    }

    /// Constructs a generation whose identity and activation-set digest are
    /// deterministically bound to an immutable control-plane content digest.
    /// This is the cross-plane identity primitive used by the activation bridge;
    /// ordinary local/test generations may continue to use [`Self::new`].
    pub fn from_content_digest(
        sequence: u64,
        description: impl Into<String>,
        digest: ContentDigest,
    ) -> Self {
        let id = GenerationId::from_digest(&digest);
        let mut activation_set = ActivationSet::new(id, sequence);
        activation_set.set_digest = digest;
        Self {
            id,
            sequence,
            description: description.into(),
            activation_set,
            behaviour: None,
        }
    }

    pub fn with_activation_set(mut self, set: ActivationSet) -> Self {
        self.activation_set = set;
        self
    }

    pub fn with_behaviour(mut self, behaviour: ResolvedBehaviour) -> Self {
        self.behaviour = Some(Arc::new(behaviour));
        self
    }
}

/// Generation tracker tracking in-flight leases with 64-way partitioned atomic counters
/// to eliminate cache line contention under 100,000+ req/sec.
pub struct ActiveGeneration {
    pub generation: Generation,
    lease_partitions: [AtomicUsize; 64],
}

impl ActiveGeneration {
    pub fn new(generation: Generation) -> Self {
        // Const array initialization
        // A per-thread counter initialised once; the const is a template for
        // the atomic, not a shared value (clippy reads const + interior
        // mutability as a footgun, which it is for static, not for this).
        #[allow(clippy::declare_interior_mutable_const)]
        const INIT: AtomicUsize = AtomicUsize::new(0);
        Self {
            generation,
            lease_partitions: [INIT; 64],
        }
    }

    pub fn behaviour(&self) -> Option<&ResolvedBehaviour> {
        self.generation.behaviour.as_deref()
    }

    #[inline(always)]
    pub fn acquire_partitioned_lease(&self, partition: usize) {
        let idx = partition & 63;
        self.lease_partitions[idx].fetch_add(1, Ordering::AcqRel);
    }

    #[inline(always)]
    pub fn release_partitioned_lease(&self, partition: usize) {
        let idx = partition & 63;
        self.lease_partitions[idx].fetch_sub(1, Ordering::Release);
    }

    pub fn acquire_lease(&self) -> u64 {
        self.acquire_partitioned_lease(0);
        self.in_flight_count()
    }

    pub fn release_lease(&self) -> u64 {
        self.release_partitioned_lease(0);
        self.in_flight_count()
    }

    /// Calculates total active in-flight requests across all 64 partitions.
    pub fn in_flight_count(&self) -> u64 {
        let mut total = 0;
        for p in &self.lease_partitions {
            total += p.load(Ordering::Relaxed) as u64;
        }
        total
    }
}

#[cfg(test)]
mod content_identity_tests {
    use super::*;

    #[test]
    fn content_digest_identity_is_stable_and_bound_to_activation_set() {
        let digest = ContentDigest::of_bytes(b"immutable-runtime-manifest-v1");
        let first = Generation::from_content_digest(7, "generation-7", digest);
        let second = Generation::from_content_digest(7, "generation-7-recreated", digest);

        assert_eq!(first.id, second.id);
        assert_eq!(first.activation_set.generation_id, first.id);
        assert_eq!(first.activation_set.sequence, 7);
        assert_eq!(first.activation_set.set_digest, digest);

        let changed = Generation::from_content_digest(
            7,
            "generation-7-different-content",
            ContentDigest::of_bytes(b"different-runtime-manifest-v1"),
        );
        assert_ne!(first.id, changed.id);
        assert_ne!(
            first.activation_set.set_digest,
            changed.activation_set.set_digest
        );
    }
}
