//! Integration events — external cross-boundary event contract (`ARC-040`).
//!
//! Delivery semantics: **at-least-once** via transactional outbox +
//! consumer-side idempotency using canonical [`IdempotencyKey`]. Unknown major
//! `spec_version`s are refused and routed to a [`DeadLetterSink`].

use std::sync::{Arc, Mutex};

use eghil_contracts::IdempotencyGate;
use eghil_foundation::futures::BoxFuture;
use eghil_foundation::{AppError, IdempotencyKey, TenantId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

/// Frozen major contract version for external integration events (`ARC-040`).
pub const INTEGRATION_SPEC_VERSION: &str = "kelson.integration/1";

/// CloudEvents-aligned cross-boundary integration envelope.
///
/// Minor additive fields are accepted without breaking deserialization via
/// `extensions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrationEnvelope {
    pub id: Uuid,
    pub spec_version: String,
    pub event_type: String,
    pub source_context: String,
    #[serde(default)]
    pub tenant_scope: Option<TenantId>,
    #[serde(with = "time::serde::iso8601")]
    pub occurred_at: OffsetDateTime,
    #[serde(default)]
    pub subject: Option<String>,
    pub data: Value,
    #[serde(default)]
    pub trace_id: Option<String>,
    #[serde(default = "default_attempt")]
    pub attempt: u32,
    #[serde(with = "time::serde::iso8601")]
    pub emitted_at: OffsetDateTime,
    #[serde(flatten, default)]
    pub extensions: serde_json::Map<String, Value>,
}

fn default_attempt() -> u32 {
    1
}

impl IntegrationEnvelope {
    /// Construct a v1 integration envelope (`spec_version = "kelson.integration/1"`).
    pub fn v1(
        event_type: impl Into<String>,
        source_context: impl Into<String>,
        tenant_scope: Option<TenantId>,
        data: Value,
    ) -> Self {
        let now = OffsetDateTime::now_utc();
        Self {
            id: Uuid::new_v4(),
            spec_version: INTEGRATION_SPEC_VERSION.to_string(),
            event_type: event_type.into(),
            source_context: source_context.into(),
            tenant_scope,
            occurred_at: now,
            subject: None,
            data,
            trace_id: None,
            attempt: 1,
            emitted_at: now,
            extensions: serde_json::Map::new(),
        }
    }

    pub fn with_subject(mut self, subject: impl Into<String>) -> Self {
        self.subject = Some(subject.into());
        self
    }

    pub fn with_trace_id(mut self, trace_id: impl Into<String>) -> Self {
        self.trace_id = Some(trace_id.into());
        self
    }

    /// Canonical consumer-side `IdempotencyKey` (P2.1.1d / P4.2.1c).
    pub fn idempotency_key(&self) -> IdempotencyKey {
        IdempotencyKey(eghil_registry::config_hash(&serde_json::json!({
            "envelope_id": self.id,
            "event_type": self.event_type,
            "tenant_scope": self.tenant_scope,
        })))
    }

    /// Validate `spec_version` according to `ARC-040`:
    /// - `"kelson.integration/1"` or `"kelson.integration/1.<minor>"` -> `Accepted`
    /// - Any other major version or malformed version -> `DeadLetter`
    pub fn check_version(&self) -> IntegrationVersionDecision {
        let Some(rest) = self.spec_version.strip_prefix("kelson.integration/") else {
            return IntegrationVersionDecision::DeadLetter {
                reason: format!("malformed spec_version: {}", self.spec_version),
            };
        };
        let major = rest.split('.').next().unwrap_or("");
        if major == "1" {
            IntegrationVersionDecision::Accepted
        } else {
            IntegrationVersionDecision::DeadLetter {
                reason: format!("unsupported major spec_version: {}", self.spec_version),
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntegrationVersionDecision {
    Accepted,
    DeadLetter { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeadLetterRecord {
    pub envelope: IntegrationEnvelope,
    pub reason: String,
    pub recorded_at: OffsetDateTime,
}

pub trait DeadLetterSink: Send + Sync {
    fn record(&self, record: DeadLetterRecord) -> BoxFuture<'_, Result<(), AppError>>;
}

#[derive(Default)]
pub struct InMemoryDeadLetterSink {
    records: Mutex<Vec<DeadLetterRecord>>,
}

impl InMemoryDeadLetterSink {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn records(&self) -> Vec<DeadLetterRecord> {
        self.records.lock().unwrap().clone()
    }
}

impl DeadLetterSink for InMemoryDeadLetterSink {
    fn record(&self, record: DeadLetterRecord) -> BoxFuture<'_, Result<(), AppError>> {
        self.records.lock().unwrap().push(record);
        Box::pin(async move { Ok(()) })
    }
}

pub trait IntegrationHandler: Send + Sync {
    fn handle(&self, envelope: &IntegrationEnvelope) -> BoxFuture<'_, Result<(), AppError>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsumeOutcome {
    Processed,
    SkippedDuplicate,
    DeadLettered { reason: String },
}

/// Consumer-side coordinator enforcing:
/// 1. `spec_version` major-version check (`ARC-040`, unknown major -> DLQ)
/// 2. At-least-once idempotency via canonical `IdempotencyKey` + `IdempotencyGate`
pub struct IntegrationConsumer {
    gate: Arc<dyn IdempotencyGate>,
    dlq: Arc<dyn DeadLetterSink>,
}

impl IntegrationConsumer {
    pub fn new(gate: Arc<dyn IdempotencyGate>, dlq: Arc<dyn DeadLetterSink>) -> Self {
        Self { gate, dlq }
    }

    pub async fn consume(
        &self,
        envelope: &IntegrationEnvelope,
        handler: &dyn IntegrationHandler,
    ) -> Result<ConsumeOutcome, AppError> {
        if let IntegrationVersionDecision::DeadLetter { reason } = envelope.check_version() {
            self.dlq
                .record(DeadLetterRecord {
                    envelope: envelope.clone(),
                    reason: reason.clone(),
                    recorded_at: OffsetDateTime::now_utc(),
                })
                .await?;
            return Ok(ConsumeOutcome::DeadLettered { reason });
        }

        let key = envelope.idempotency_key();
        if self.gate.check(&key).await? {
            return Ok(ConsumeOutcome::SkippedDuplicate);
        }

        handler.handle(envelope).await?;
        self.gate.mark_done(&key).await?;
        Ok(ConsumeOutcome::Processed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::InMemoryIdempotencyGate;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingHandler {
        calls: Arc<AtomicUsize>,
    }

    impl IntegrationHandler for CountingHandler {
        fn handle(&self, _envelope: &IntegrationEnvelope) -> BoxFuture<'_, Result<(), AppError>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn t4_4_integration_envelope_round_trip_and_minor_additivity() {
        let raw = json!({
            "id": Uuid::new_v4(),
            "spec_version": "kelson.integration/1.2",
            "event_type": "kelson.patient.registered",
            "source_context": "patients",
            "tenant_scope": null,
            "occurred_at": "2026-11-12T10:00:00Z",
            "subject": "patient-42",
            "data": { "mrn": "A-100" },
            "trace_id": "trace-1",
            "attempt": 1,
            "emitted_at": "2026-11-12T10:00:01Z",
            "minor_additive_field": "ignored-cleanly"
        });
        let env: IntegrationEnvelope = serde_json::from_value(raw).unwrap();
        assert_eq!(env.check_version(), IntegrationVersionDecision::Accepted);
        assert_eq!(env.extensions["minor_additive_field"], "ignored-cleanly");
    }

    #[tokio::test]
    async fn t4_5_unknown_major_version_routes_to_dlq_without_handler_call() {
        let gate = Arc::new(InMemoryIdempotencyGate::new());
        let dlq = Arc::new(InMemoryDeadLetterSink::new());
        let consumer = IntegrationConsumer::new(gate, dlq.clone());
        let calls = Arc::new(AtomicUsize::new(0));
        let handler = CountingHandler {
            calls: calls.clone(),
        };

        let mut env = IntegrationEnvelope::v1(
            "kelson.patient.registered",
            "patients",
            None,
            json!({"ok": true}),
        );
        env.spec_version = "kelson.integration/2".to_string();

        let outcome = consumer.consume(&env, &handler).await.unwrap();
        assert!(matches!(outcome, ConsumeOutcome::DeadLettered { .. }));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(dlq.records().len(), 1);
    }

    #[tokio::test]
    async fn t4_6_replay_same_envelope_is_idempotent_via_canonical_key() {
        let gate = Arc::new(InMemoryIdempotencyGate::new());
        let dlq = Arc::new(InMemoryDeadLetterSink::new());
        let consumer = IntegrationConsumer::new(gate, dlq);
        let calls = Arc::new(AtomicUsize::new(0));
        let handler = CountingHandler {
            calls: calls.clone(),
        };

        let env = IntegrationEnvelope::v1(
            "kelson.appointment.booked",
            "scheduling",
            Some(TenantId::new()),
            json!({"slot": 1}),
        );

        assert_eq!(
            consumer.consume(&env, &handler).await.unwrap(),
            ConsumeOutcome::Processed
        );
        assert_eq!(
            consumer.consume(&env, &handler).await.unwrap(),
            ConsumeOutcome::SkippedDuplicate
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
