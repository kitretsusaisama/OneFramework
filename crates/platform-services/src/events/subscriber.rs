//! Event subscriber handler interface.

use super::event_envelope::EventEnvelope;
use kernel::error::AppError;
use std::future::Future;
use std::pin::Pin;

pub type EventHandlerFuture = Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>>;
pub type EventHandlerFn = Box<dyn Fn(EventEnvelope) -> EventHandlerFuture + Send + Sync>;
