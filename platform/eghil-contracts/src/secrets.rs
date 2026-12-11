//! SecretProvider port and reference-not-value types (`P7.1.1a`, ADR-0039).
//!
//! Configuration holds [`SecretRef`] (never plaintext); providers resolve refs
//! into [`eghil_foundation::Secret`] on demand.

use std::sync::mpsc::Sender;
use std::time::Duration;

use eghil_foundation::{AppError, BoxFuture, Secret, TenantId};
use serde::{Deserialize, Serialize};

/// Provider identifier (e.g. `"env"`, `"file"`, `"fake"`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ProviderId(pub String);

impl ProviderId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

/// Optional version pin for a secret reference.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SecretVersion(pub String);

/// Bounded-staleness policy when a provider is temporarily unreachable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StalePolicy {
    /// Fail closed if the cached secret is older than `Duration`.
    FailClosed(Duration),
    /// Serve last-known-good secret up to `Duration` before failing closed.
    LastKnownGood(Duration),
}

/// Reference-not-value carrier stored in configuration and Application Plans.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretRef {
    pub provider: ProviderId,
    pub name: String,
    pub version: Option<SecretVersion>,
    pub ttl_policy: StalePolicy,
    /// Optional tenant scope so cross-tenant secret references cannot collide.
    #[serde(default)]
    pub tenant_scope: Option<TenantId>,
}

impl SecretRef {
    pub fn new(provider: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            provider: ProviderId::new(provider),
            name: name.into(),
            version: None,
            ttl_policy: StalePolicy::FailClosed(Duration::from_secs(0)),
            tenant_scope: None,
        }
    }

    pub fn with_tenant(mut self, tenant: TenantId) -> Self {
        self.tenant_scope = Some(tenant);
        self
    }

    pub fn with_stale_policy(mut self, policy: StalePolicy) -> Self {
        self.ttl_policy = policy;
        self
    }
}

/// Diagnostic metadata returned by [`SecretProvider::describe`] — NEVER contains secret material.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretMetadata {
    pub provider: ProviderId,
    pub name: String,
    pub version: Option<SecretVersion>,
    pub available: bool,
    pub redacted_source: String,
}

/// Notification emitted when a watched secret rotates or is revoked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RotationEvent {
    pub provider: ProviderId,
    pub name: String,
    pub version: Option<SecretVersion>,
    pub revoked: bool,
}

/// Errors returned by [`SecretProvider`] implementations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretError {
    NotFound(String),
    PermissionDenied(String),
    Unavailable(String),
    InvalidRef(String),
}

impl std::fmt::Display for SecretError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(m) => write!(f, "secret not found: {m}"),
            Self::PermissionDenied(m) => write!(f, "secret permission denied: {m}"),
            Self::Unavailable(m) => write!(f, "secret provider unavailable: {m}"),
            Self::InvalidRef(m) => write!(f, "invalid secret ref: {m}"),
        }
    }
}

impl std::error::Error for SecretError {}

impl From<SecretError> for AppError {
    fn from(err: SecretError) -> Self {
        match err {
            SecretError::NotFound(m) => AppError::not_found(m),
            SecretError::PermissionDenied(m) => AppError::denied(m),
            SecretError::Unavailable(m) => AppError::internal(m),
            SecretError::InvalidRef(m) => AppError::validation(m),
        }
    }
}

/// Opaque handle returned by [`SecretProvider::watch`].
#[derive(Debug, Default)]
pub struct WatchHandle {
    pub active: bool,
}

/// Sync secret custody port (`P7.1.1a`).
///
/// Implementations never embed plaintext in `Debug`, `Display`, or `describe`.
pub trait SecretProvider: Send + Sync {
    fn fetch(&self, r: &SecretRef) -> Result<Secret, SecretError>;
    fn watch(&self, tx: Sender<RotationEvent>) -> Result<WatchHandle, SecretError>;
    fn describe(&self, r: &SecretRef) -> SecretMetadata;
}

/// Opaque, short-lived lease identifier returned for dynamically generated
/// credentials. It is deliberately not serializable into application config.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SecretLeaseId(String);

impl SecretLeaseId {
    pub fn new(value: impl Into<String>) -> Result<Self, SecretError> {
        let value = value.into();
        if value.is_empty() || value.len() > 512 || value.chars().any(char::is_control) {
            return Err(SecretError::InvalidRef(
                "invalid secret lease identifier".into(),
            ));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for SecretLeaseId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretLeaseId([REDACTED])")
    }
}

/// Request for a provider-issued database/API credential. Providers must cap
/// TTLs independently; the caller-provided TTL is a request, not authority.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretLeaseRequest {
    pub secret_ref: SecretRef,
    pub requested_ttl: Duration,
    pub renewable: bool,
}

impl SecretLeaseRequest {
    pub fn validate(&self) -> Result<(), SecretError> {
        if self.secret_ref.name.is_empty()
            || self.secret_ref.name.len() > 512
            || self.secret_ref.name.chars().any(char::is_control)
            || self.secret_ref.provider.0.is_empty()
            || self.secret_ref.provider.0.len() > 128
            || self.secret_ref.provider.0.chars().any(char::is_control)
        {
            return Err(SecretError::InvalidRef(
                "secret reference is invalid".into(),
            ));
        }
        if self.requested_ttl < Duration::from_secs(1)
            || self.requested_ttl > Duration::from_secs(24 * 60 * 60)
        {
            return Err(SecretError::InvalidRef(
                "requested secret lease TTL must be 1 second to 24 hours".into(),
            ));
        }
        Ok(())
    }
}

/// A lease handle can be persisted as metadata, but the associated secret
/// value is in-memory only and uses the foundation's redacting Secret carrier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretLeaseHandle {
    pub id: SecretLeaseId,
    pub version: Option<SecretVersion>,
    pub ttl: Duration,
    pub renewable: bool,
}

pub struct LeasedSecret {
    pub handle: SecretLeaseHandle,
    secret: Secret,
}

impl LeasedSecret {
    pub fn new(handle: SecretLeaseHandle, secret: Secret) -> Self {
        Self { handle, secret }
    }

    /// Secret exposure remains an explicit, grep-able operation on the
    /// foundation Secret type; this getter does not clone plaintext.
    pub fn secret(&self) -> &Secret {
        &self.secret
    }
}

impl std::fmt::Debug for LeasedSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LeasedSecret")
            .field("handle", &self.handle)
            .field("secret", &"[REDACTED]")
            .finish()
    }
}

/// Dynamic credential lifecycle port. Implementations should map issue/renew/
/// revoke to the provider's native lease API (for example Vault database
/// credentials) and must make revoke idempotent. Expiry or provider ambiguity
/// fails closed; stale credentials are never silently extended locally.
pub trait DynamicSecretProvider: Send + Sync {
    fn issue<'a>(
        &'a self,
        request: &'a SecretLeaseRequest,
    ) -> BoxFuture<'a, Result<LeasedSecret, SecretError>>;

    fn renew<'a>(
        &'a self,
        lease: &'a LeasedSecret,
        requested_ttl: Duration,
    ) -> BoxFuture<'a, Result<LeasedSecret, SecretError>>;

    fn revoke<'a>(&'a self, lease: &'a SecretLeaseHandle)
        -> BoxFuture<'a, Result<(), SecretError>>;
}

#[cfg(test)]
mod lease_contract_tests {
    use super::*;

    #[test]
    fn lease_request_enforces_ttl_and_reference_bounds() {
        let request = SecretLeaseRequest {
            secret_ref: SecretRef::new("vault", "database/creds/app"),
            requested_ttl: Duration::from_secs(300),
            renewable: true,
        };
        assert!(request.validate().is_ok());
        let mut invalid = request;
        invalid.requested_ttl = Duration::ZERO;
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn leased_secret_debug_redacts_value_and_lease_id() {
        let handle = SecretLeaseHandle {
            id: SecretLeaseId::new("lease-sensitive-identifier").unwrap(),
            version: Some(SecretVersion("v1".into())),
            ttl: Duration::from_secs(60),
            renewable: true,
        };
        let lease = LeasedSecret::new(handle, Secret::new("secret-that-must-not-print"));
        let debug = format!("{lease:?}");
        assert!(!debug.contains("secret-that-must-not-print"));
        assert!(!debug.contains("lease-sensitive-identifier"));
        assert!(debug.contains("REDACTED"));
    }
}
