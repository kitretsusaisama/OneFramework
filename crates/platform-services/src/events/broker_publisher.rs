//! Broker-neutral publisher adapter for KF-04.
//!
//! Concrete Kafka/NATS/RabbitMQ clients implement [`BrokerTransport`] and must
//! classify failures from their transport's actual dispatch/ack state. This
//! adapter supplies a stable event identity and immutable serialized envelope;
//! it never guesses delivery certainty from error text.

use super::event_envelope::EventEnvelope;
use super::publisher::{
    EventPublisher, PublishFailure, PublishFailureKind, PublishFuture, PublishOutcomeFuture,
};
use kernel::error::AppError;
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use uuid::Uuid;

pub type BrokerPublishFuture =
    Pin<Box<dyn Future<Output = Result<BrokerReceipt, BrokerTransportError>> + Send>>;

/// Wire request passed to a concrete broker client.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrokerPublishRequest {
    /// Stable event identity; unchanged across relay retries and reconciliation.
    pub event_id: Uuid,
    /// Equal to `event_id` in canonical text form. Broker adapters should use
    /// this value as the provider idempotency key when the broker supports it.
    pub idempotency_key: String,
    pub event_type: String,
    pub topic: String,
    pub tenant_id: String,
    /// Serialized complete event envelope, not just its business payload.
    pub envelope_bytes: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct BrokerReceipt {
    pub broker_message_id: Option<String>,
}

#[derive(Debug)]
pub struct BrokerTransportError {
    pub error: AppError,
    pub certainty: PublishFailureKind,
}

/// The only provider-specific surface required by the platform publisher.
/// Implementations must map provider acknowledgements and failures precisely:
/// a timeout after bytes may have reached the broker is `UnknownOutcome`.
pub trait BrokerTransport: Send + Sync + 'static {
    fn publish(&self, request: BrokerPublishRequest) -> BrokerPublishFuture;
}

pub struct BrokerEventPublisher<T> {
    transport: Arc<T>,
}

impl<T> BrokerEventPublisher<T>
where
    T: BrokerTransport,
{
    pub fn new(transport: Arc<T>) -> Self {
        Self { transport }
    }

    fn request(event: EventEnvelope) -> Result<BrokerPublishRequest, PublishFailure> {
        let event_id = event.id.0;
        let envelope_bytes = serde_json::to_vec(&event).map_err(|error| PublishFailure {
            error: AppError::validation(format!("event envelope serialization failed: {error}")),
            kind: PublishFailureKind::PermanentNotAccepted,
        })?;
        Ok(BrokerPublishRequest {
            event_id,
            idempotency_key: event_id.to_string(),
            event_type: event.event_type.clone(),
            topic: event.topic.clone(),
            tenant_id: event.tenant_id.to_string(),
            envelope_bytes,
        })
    }
}

impl<T> EventPublisher for BrokerEventPublisher<T>
where
    T: BrokerTransport,
{
    fn publish(&self, event: EventEnvelope) -> PublishFuture {
        let future = self.publish_with_outcome(event);
        Box::pin(async move { future.await.map_err(|failure| failure.error) })
    }

    fn publish_with_outcome(&self, event: EventEnvelope) -> PublishOutcomeFuture {
        let request = match Self::request(event) {
            Ok(request) => request,
            Err(failure) => return Box::pin(std::future::ready(Err(failure))),
        };
        let transport = Arc::clone(&self.transport);
        Box::pin(async move {
            transport
                .publish(request)
                .await
                .map(|_| ())
                .map_err(|failure| PublishFailure {
                    error: failure.error,
                    kind: failure.certainty,
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::identity::TenantId;
    use std::sync::Mutex;

    #[derive(Default)]
    struct CaptureTransport {
        requests: Mutex<Vec<BrokerPublishRequest>>,
    }

    impl BrokerTransport for CaptureTransport {
        fn publish(&self, request: BrokerPublishRequest) -> BrokerPublishFuture {
            self.requests.lock().unwrap().push(request);
            Box::pin(async { Ok(BrokerReceipt::default()) })
        }
    }

    #[tokio::test]
    async fn broker_request_uses_stable_event_id_not_payload_derived_key() {
        let transport = Arc::new(CaptureTransport::default());
        let publisher = BrokerEventPublisher::new(Arc::clone(&transport));
        let event = EventEnvelope::new(
            "invoice.paid",
            TenantId::new(),
            serde_json::json!({"invoice": 7}),
        );
        let event_id = event.id.0;

        publisher.publish_with_outcome(event).await.unwrap();

        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].event_id, event_id);
        assert_eq!(requests[0].idempotency_key, event_id.to_string());
        let decoded: EventEnvelope = serde_json::from_slice(&requests[0].envelope_bytes).unwrap();
        assert_eq!(decoded.id.0, event_id);
    }
}
