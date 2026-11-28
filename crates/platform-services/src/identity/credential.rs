//! Credential representations and authentication verification.

use kernel::error::AppError;
use kernel::identity::PrincipalId;
use serde::{Deserialize, Serialize};

/// Type of credential presented during authentication.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum CredentialKind {
    PasswordHash(String),
    ApiKey(String),
    JwtBearer(String),
    MtlsCertificateSubject(String),
}

/// Represents an authenticatable credential linked to a principal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Credential {
    pub principal_id: PrincipalId,
    pub kind: CredentialKind,
    pub is_active: bool,
}

impl Credential {
    pub fn new(principal_id: PrincipalId, kind: CredentialKind) -> Self {
        Self {
            principal_id,
            kind,
            is_active: true,
        }
    }

    pub fn assert_active(&self) -> Result<(), AppError> {
        if !self.is_active {
            return Err(AppError::unauthorized("Credential is inactive or revoked"));
        }
        Ok(())
    }
}
