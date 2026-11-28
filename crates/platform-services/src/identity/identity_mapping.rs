//! Maps external identity provider subjects to internal principals.

use kernel::identity::PrincipalId;
use serde::{Deserialize, Serialize};

/// Binding between an external IdP (OIDC, SAML, GitHub) and a platform principal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityMapping {
    pub provider: String,
    pub external_subject: String,
    pub principal_id: PrincipalId,
}

impl IdentityMapping {
    pub fn new(
        provider: impl Into<String>,
        external_subject: impl Into<String>,
        principal_id: PrincipalId,
    ) -> Self {
        Self {
            provider: provider.into(),
            external_subject: external_subject.into(),
            principal_id,
        }
    }
}
