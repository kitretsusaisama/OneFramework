//! Organization domain and service error catalog.

use kernel::identity::{OrganizationId, PrincipalId};
use thiserror::Error;

/// Errors arising within organization lifecycle and membership operations.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum OrganizationError {
    #[error("Organization {0} was not found")]
    NotFound(OrganizationId),

    #[error("Organization with slug '{0}' already exists")]
    SlugAlreadyExists(String),

    #[error("Cannot remove the last owner of organization {0}")]
    LastOwnerRemovalDenied(OrganizationId),

    #[error("Principal {0} is unauthorized to transfer ownership of organization {1}")]
    UnauthorizedOwnerTransfer(PrincipalId, OrganizationId),

    #[error("Illegal organization state transition: {0}")]
    InvalidStateTransition(String),

    #[error("Organization {0} is suspended: {1}")]
    Suspended(OrganizationId, String),

    #[error("Principal {0} is already a member of organization {1}")]
    MemberAlreadyExists(PrincipalId, OrganizationId),

    #[error("Principal {0} is not a member of organization {1}")]
    MemberNotFound(PrincipalId, OrganizationId),

    #[error("Storage error: {0}")]
    Storage(String),
}
