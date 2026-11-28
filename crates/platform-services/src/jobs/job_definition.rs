//! Durable job definition and execution contract.

use super::retry_policy::RetryPolicy;
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobDefinition {
    pub id: Uuid,
    pub name: String,
    pub tenant_id: TenantId,
    pub idempotency_key: Option<String>,
    pub payload: serde_json::Value,
    pub retry_policy: RetryPolicy,
}

impl JobDefinition {
    pub fn new(name: impl Into<String>, tenant_id: TenantId, payload: serde_json::Value) -> Self {
        Self {
            id: Uuid::now_v7(),
            name: name.into(),
            tenant_id,
            idempotency_key: None,
            payload,
            retry_policy: RetryPolicy::default(),
        }
    }

    pub fn with_idempotency_key(mut self, key: impl Into<String>) -> Self {
        self.idempotency_key = Some(key.into());
        self
    }
}
