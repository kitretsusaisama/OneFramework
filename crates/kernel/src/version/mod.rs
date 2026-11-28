//! Versioning, semantic versions, and monotonic revision trackers.

pub mod revision;
pub mod semantic;

pub use revision::{AuthorizationRevision, ConfigRevision, FeatureRevision};
pub use semantic::SemVer;
pub type SemanticVersion = SemVer;
