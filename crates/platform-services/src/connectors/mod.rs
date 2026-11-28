//! Enterprise Outbound Connectors, SSRF prevention, and secret resolution.

pub mod connector;
pub mod secret_resolver;
pub mod ssrf;

pub use connector::{
    ConnectorConfig, ConnectorError, ConnectorOutcome, EnterpriseOutboundConnector,
};
pub use secret_resolver::{
    InMemorySecretResolver, SecretRef, SecretResolver, SecretResolverError,
};
pub use ssrf::{SsrfError, SsrfGuard};
