//! Standard event envelope for asynchronous event messaging.

use kernel::identity::{CorrelationId, ExecutionId, TenantId};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EventId(pub Uuid);

impl EventId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }
}

impl Default for EventId {
    fn default() -> Self {
        Self::new()
    }
}

/// Strongly typed envelope carrying event metadata and serialized payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventEnvelope {
    pub id: EventId,
    pub event_type: String,
    /// Broker routing destination; for local event-bus compatibility this defaults to event_type.
    pub topic: String,
    pub tenant_id: TenantId,
    pub correlation_id: CorrelationId,
    pub execution_id: ExecutionId,
    pub timestamp: OffsetDateTime,
    pub payload: serde_json::Value,
}

impl EventEnvelope {
    pub fn new(
        event_type: impl Into<String>,
        tenant_id: TenantId,
        payload: serde_json::Value,
    ) -> Self {
        let event_type = event_type.into();
        Self {
            id: EventId::new(),
            topic: event_type.clone(),
            event_type,
            tenant_id,
            correlation_id: CorrelationId::new(),
            execution_id: ExecutionId::new(),
            timestamp: OffsetDateTime::now_utc(),
            payload,
        }
    }

    /// Stable identity for broker and consumer deduplication. Business payloads
    /// are deliberately excluded: two distinct events may carry identical data.
    pub fn idempotency_key(&self) -> String {
        self.id.0.to_string()
    }
}
