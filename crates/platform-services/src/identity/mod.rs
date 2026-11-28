//! Identity, credentials, sessions, and memberships.

pub mod authorization;
pub mod credential;
pub mod delegation;
pub mod federation;
pub mod identity_mapping;
pub mod membership;
pub mod session;
pub mod token;

pub use authorization::AuthorizationAdministrationService;
pub use credential::{Credential, CredentialKind};
pub use delegation::{
    DelegationAuthorityService, DelegationGrantRecord, DelegationGrantStore,
    InMemoryDelegationGrantStore,
};
pub use federation::{
    FederatedClaims, FederatedIdentity, FederationError, GroupMappingRule,
    IdentityFederationProvider, JwksKey, JwksKeySet, StandardIdentityFederationValidator,
    VerifiedFederatedClaims,
};
pub use identity_mapping::IdentityMapping;
pub use membership::Membership;
pub use session::{Session, SessionId};
pub use token::{AuthClaims, TokenEngine};
