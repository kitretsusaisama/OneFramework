//! Outbound webhook subscription contract (`P5.1.3`).
//!
//! Moved from `adapters/eghil-webhooks` to `platform/eghil-contracts` so no port
//! trait lives inside an adapter crate (`PORT-LOCATION`).

use eghil_foundation::{AppError, TenantId};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// One subscribed endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookSubscription {
    pub id: Uuid,
    pub url: String,
    /// Event names to deliver (`..` suffix = module wildcard: `order..`).
    pub events: Vec<String>,
    /// HMAC secret; stored by the application via its secret envelope.
    pub secret: String,
    #[serde(default)]
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<TenantId>,
    #[serde(with = "time::serde::iso8601")]
    pub created_at: OffsetDateTime,
}

impl WebhookSubscription {
    pub fn matches_event(&self, event: &str) -> bool {
        self.events.iter().any(|pattern| {
            pattern == event
                || pattern == "*"
                || pattern
                    .strip_suffix("..")
                    .is_some_and(|prefix| event.starts_with(prefix))
        })
    }
}

/// Subscription storage port.
pub trait WebhookStore: Send + Sync {
    fn save(&self, subscription: WebhookSubscription) -> Result<(), AppError>;
    fn delete(&self, id: Uuid) -> Result<(), AppError>;
    fn active_for_event(&self, event: &str) -> Result<Vec<WebhookSubscription>, AppError>;
    fn all(&self) -> Result<Vec<WebhookSubscription>, AppError>;
}
