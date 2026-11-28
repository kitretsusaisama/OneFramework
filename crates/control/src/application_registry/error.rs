//! Application registry domain and service errors.

use kernel::identity::{ApplicationId, EnvironmentId, OrganizationId};
use thiserror::Error;

/// Errors arising within application registration and environment management.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ApplicationRegistryError {
    #[error("Application {0} was not found")]
    ApplicationNotFound(ApplicationId),

    #[error("Application slug '{0}' already exists in organization {1}")]
    SlugAlreadyExists(String, OrganizationId),

    #[error("Environment {0} was not found")]
    EnvironmentNotFound(EnvironmentId),

    #[error("Environment '{0}' already exists in application {1}")]
    EnvironmentAlreadyExists(String, ApplicationId),

    #[error("Invalid environment configuration: {0}")]
    InvalidConfiguration(String),

    #[error("Storage error: {0}")]
    Storage(String),
}
