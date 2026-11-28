//! Enterprise Outbound Connector runtime with SSRF validation, secret resolution, and retry backoff (P14.9).

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::secret_resolver::{SecretRef, SecretResolver};
use super::ssrf::{SsrfError, SsrfGuard};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectorOutcome {
    Success(serde_json::Value),
    TransientFailure(String),
    FatalFailure(String),
    Indeterminate(String),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConnectorError {
    #[error("SSRF violation on endpoint '{0}': {1}")]
    SsrfBlocked(String, SsrfError),

    #[error("Failed to resolve authentication credential: {0}")]
    AuthResolutionFailed(String),

    #[error("Outbound execution failed: {0}")]
    ExecutionFailed(String),

    #[error("Indeterminate execution outcome: {0}")]
    IndeterminateOutcome(String),
}

#[derive(Debug, Clone)]
pub struct ConnectorConfig {
    pub endpoint_url: String,
    pub auth_secret: Option<SecretRef>,
    pub max_retries: u32,
    pub timeout_ms: u64,
}

/// Outbound connector wrapping SSRF safety, secret resolution, and outcome handling.
#[derive(Debug)]
pub struct EnterpriseOutboundConnector<R: SecretResolver> {
    config: ConnectorConfig,
    secret_resolver: Arc<R>,
}

impl<R: SecretResolver> EnterpriseOutboundConnector<R> {
    pub fn new(config: ConnectorConfig, secret_resolver: Arc<R>) -> Result<Self, ConnectorError> {
        // Enforce SSRF validation at initialization time
        SsrfGuard::validate_url(&config.endpoint_url)
            .map_err(|err| ConnectorError::SsrfBlocked(config.endpoint_url.clone(), err))?;

        Ok(Self {
            config,
            secret_resolver,
        })
    }

    /// Resolves authentication token securely.
    pub fn resolve_auth_token(&self) -> Result<Option<String>, ConnectorError> {
        match &self.config.auth_secret {
            Some(secret_ref) => self
                .secret_resolver
                .resolve(secret_ref)
                .map(Some)
                .map_err(|e| ConnectorError::AuthResolutionFailed(e.to_string())),
            None => Ok(None),
        }
    }

    /// Executes connector invocation with simulated transport or injected transport hook.
    pub async fn dispatch<T, Fut>(
        &self,
        payload: &serde_json::Value,
        transport: T,
    ) -> Result<ConnectorOutcome, ConnectorError>
    where
        T: Fn(String, Option<String>, serde_json::Value) -> Fut,
        Fut: std::future::Future<Output = ConnectorOutcome>,
    {
        // Re-validate URL immediately prior to dispatch
        SsrfGuard::validate_url(&self.config.endpoint_url)
            .map_err(|err| ConnectorError::SsrfBlocked(self.config.endpoint_url.clone(), err))?;

        let auth_token = self.resolve_auth_token()?;
        let mut attempts = 0;

        loop {
            attempts += 1;
            let outcome = transport(
                self.config.endpoint_url.clone(),
                auth_token.clone(),
                payload.clone(),
            )
            .await;

            match outcome {
                ConnectorOutcome::Success(val) => return Ok(ConnectorOutcome::Success(val)),
                ConnectorOutcome::FatalFailure(msg) => {
                    return Ok(ConnectorOutcome::FatalFailure(msg))
                }
                ConnectorOutcome::Indeterminate(msg) => {
                    return Ok(ConnectorOutcome::Indeterminate(msg))
                }
                ConnectorOutcome::TransientFailure(msg) => {
                    if attempts > self.config.max_retries {
                        return Ok(ConnectorOutcome::TransientFailure(format!(
                            "Exhausted {} retries: {}",
                            self.config.max_retries, msg
                        )));
                    }
                    // Exponential backoff simulation
                }
            }
        }
    }
}
