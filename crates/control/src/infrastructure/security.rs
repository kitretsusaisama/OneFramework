//! Zero-trust infrastructure security, workload identity, and short-lived credential rotation (P16.13).

use kernel::infra::InfrastructureError;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Short-lived mutual authentication credential issued to an infrastructure node or agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfrastructureAgentCredential {
    pub agent_id: String,
    pub workload_identity: String,
    pub token: String,
    pub issued_at_epoch_ms: u64,
    pub expires_at_epoch_ms: u64,
    pub is_revoked: bool,
}

/// Zero-trust security manager validating mutual authentication and fast-fail revocation.
#[derive(Debug, Default, Clone)]
pub struct ZeroTrustInfrastructureSecurity {
    credentials: Arc<RwLock<HashMap<String, InfrastructureAgentCredential>>>,
}

impl ZeroTrustInfrastructureSecurity {
    pub fn new() -> Self {
        Self::default()
    }

    /// Issues a short-lived mutual TLS/workload identity token to an infrastructure agent.
    pub fn issue_credential(
        &self,
        agent_id: impl Into<String>,
        workload_identity: impl Into<String>,
        validity_duration_ms: u64,
        now_epoch_ms: u64,
    ) -> InfrastructureAgentCredential {
        let agent = agent_id.into();
        let cred = InfrastructureAgentCredential {
            agent_id: agent.clone(),
            workload_identity: workload_identity.into(),
            token: format!("ksn-zt-{}-{}", agent, now_epoch_ms),
            issued_at_epoch_ms: now_epoch_ms,
            expires_at_epoch_ms: now_epoch_ms + validity_duration_ms,
            is_revoked: false,
        };

        let mut map = self.credentials.write().unwrap();
        map.insert(agent, cred.clone());
        cred
    }

    /// Immediately revokes an agent's credentials fail-closed.
    pub fn revoke_credential(&self, agent_id: &str, _reason: &str) -> bool {
        let mut map = self.credentials.write().unwrap();
        if let Some(cred) = map.get_mut(agent_id) {
            cred.is_revoked = true;
            true
        } else {
            false
        }
    }

    /// Authenticates an infrastructure agent against zero-trust policy.
    pub fn authenticate(
        &self,
        agent_id: &str,
        presented_token: &str,
        now_epoch_ms: u64,
    ) -> Result<String, InfrastructureError> {
        let map = self.credentials.read().unwrap();
        let cred = map
            .get(agent_id)
            .ok_or_else(|| InfrastructureError::PermissionDenied {
                reason: format!(
                    "Agent '{}' has no registered zero-trust credentials",
                    agent_id
                ),
            })?;

        // 1. Revocation check (Fail-Closed)
        if cred.is_revoked {
            return Err(InfrastructureError::PermissionDenied {
                reason: format!(
                    "Zero-trust credential for agent '{}' has been revoked",
                    agent_id
                ),
            });
        }

        // 2. Token match check
        if cred.token != presented_token {
            return Err(InfrastructureError::PermissionDenied {
                reason: "Presented token does not match active credential".to_string(),
            });
        }

        // 3. Expiration check
        if now_epoch_ms > cred.expires_at_epoch_ms {
            return Err(InfrastructureError::PermissionDenied {
                reason: format!("Credential expired at epoch {}", cred.expires_at_epoch_ms),
            });
        }

        Ok(cred.workload_identity.clone())
    }
}
