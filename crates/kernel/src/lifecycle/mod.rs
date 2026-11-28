//! Generic lifecycle states, boot progression, ownership, and explicit transitions.

pub mod ownership;
pub mod resource_envelope;
pub mod state;
pub mod transition;

pub use ownership::{
    Acquisition, LeakReport, LeakedResource, OwnerKind, ResourceId, ResourceLedger,
};
pub use resource_envelope::{
    DynamicResourceEnvelope, DynamicResourceKind, ResourceDependency, ResourceScope, TrustTier,
};
pub use state::{AppState, LifecycleState, Phase};
pub use transition::{validate_app_transition, validate_transition};
