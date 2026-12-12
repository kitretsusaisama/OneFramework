//! Immutable runtime generation lifecycle, leases, and activation sets.

pub mod activation_set;
pub mod behaviour;
// generation::generation is the module that owns the Generation type; the
// path is historical, and renaming the file would move a public module path.
#[allow(clippy::module_inception)]
pub mod generation;
pub mod generation_lease;
pub mod generation_registry;
pub mod lifecycle;
pub mod pinning;
pub mod resource_graph;

pub use activation_set::ActivationSet;
pub use behaviour::ResolvedBehaviour;
pub use generation::{ActiveGeneration, Generation};
pub use generation_lease::GenerationLease;
pub use generation_registry::GenerationRegistry;
pub use lifecycle::{
    AuthoritativeCommitPoint, DurableGenerationCoordinator, GenerationError, GenerationState,
    ProcessLocalGenerationCoordinator,
};
pub use pinning::{EpochRegistry, RequestLease};
pub use resource_graph::ResourceGraph;
