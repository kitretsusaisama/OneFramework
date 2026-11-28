//! Event publisher interface with explicit delivery-certainty semantics.

use super::event_envelope::EventEnvelope;
use kernel::error::AppError;
use std::future::Future;
use std::pin::Pin;

pub type PublishFuture = Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>>;
pub type PublishOutcomeFuture = Pin<Box<dyn Future<Output = Result<(), PublishFailure>> + Send>>;

/// What a publisher can prove about a failed publish attempt.
///
/// Retry is safe only when the publisher proves that the message was not accepted.
/// `UnknownOutcome` is the conservative default for legacy publishers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishFailureKind {
    /// Request was rejected before broker acceptance; transient retry is safe.
    RetryableNotAccepted,
    /// Broker or local validation proved the event was not accepted and will not succeed.
    PermanentNotAccepted,
    /// Broker explicitly throttled/rejected the request without accepting it.
    RateLimited { retry_after_ms: Option<u64> },
    /// The message may have been accepted; blind retry could duplicate side effects.
    UnknownOutcome,
}

#[derive(Debug)]
pub struct PublishFailure {
    pub error: AppError,
    pub kind: PublishFailureKind,
}

pub trait EventPublisher: Send + Sync {
    /// Legacy publishing contract. New adapters should override `publish_with_outcome`
    /// and report delivery certainty rather than relying on error strings.
    fn publish(&self, event: EventEnvelope) -> PublishFuture;

    /// Publishes with an explicit certainty classification.
    ///
    /// The default is intentionally conservative: old implementations do not prove
    /// non-acceptance, so any failure is treated as an unknown outcome and parked for
    /// reconciliation instead of being blindly retried.
    fn publish_with_outcome(&self, event: EventEnvelope) -> PublishOutcomeFuture {
        let future = self.publish(event);
        Box::pin(async move {
            future.await.map_err(|error| PublishFailure {
                error,
                kind: PublishFailureKind::UnknownOutcome,
            })
        })
    }
}
