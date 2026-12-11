//! Cross-boundary messaging port (`P5.3.2a`, L-07).
//!
//! Delivery semantics: **at-least-once** + consumer-side idempotency via
//! canonical [`IdempotencyKey`].

use std::collections::BTreeMap;

use eghil_foundation::{AppError, BoxFuture, IdempotencyKey, TenantId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessagingEnvelope {
    pub id: Uuid,
    pub stream: String,
    #[serde(default)]
    pub partition_key: Option<String>,
    #[serde(default)]
    pub tenant_scope: Option<TenantId>,
    pub event_type: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    pub payload: Value,
    pub idempotency_key: IdempotencyKey,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishReceipt {
    pub message_id: String,
    pub stream: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessagingDelivery {
    pub receipt_id: String,
    pub envelope: MessagingEnvelope,
    pub attempt: u32,
}

/// Consumer-owned messaging port (`P5.3.2a`).
pub trait MessagingPort: Send + Sync {
    fn publish(
        &self,
        envelope: MessagingEnvelope,
    ) -> BoxFuture<'_, Result<PublishReceipt, AppError>>;

    fn read_group(
        &self,
        tenant: Option<TenantId>,
        stream: &str,
        group: &str,
        consumer: &str,
        count: usize,
    ) -> BoxFuture<'_, Result<Vec<MessagingDelivery>, AppError>>;

    fn ack(
        &self,
        tenant: Option<TenantId>,
        stream: &str,
        group: &str,
        receipt_id: &str,
    ) -> BoxFuture<'_, Result<(), AppError>>;

    fn nack_to_dlq(
        &self,
        tenant: Option<TenantId>,
        stream: &str,
        group: &str,
        delivery: &MessagingDelivery,
        reason: &str,
    ) -> BoxFuture<'_, Result<(), AppError>>;
}
