//! Organization management and lifecycle governance for multi-tenant enterprise fleets.

pub mod aggregate;
pub mod error;
pub mod service;

pub use aggregate::{Organization, OrganizationRole, OrganizationState};
pub use error::OrganizationError;
pub use service::{InMemoryOrganizationRepository, OrganizationService};
