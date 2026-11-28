//! Application registry and multi-environment management for Kelson fleets.

pub mod aggregate;
pub mod error;
pub mod service;

pub use aggregate::{Application, Environment, EnvironmentType};
pub use error::ApplicationRegistryError;
pub use service::{ApplicationRegistryService, InMemoryApplicationRegistry};
