//! In-memory and distributed event bus.

use super::event_envelope::EventEnvelope;
use super::publisher::EventPublisher;
use super::subscriber::EventHandlerFn;
use kernel::error::AppError;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::RwLock;

#[derive(Default)]
pub struct EventBus {
    subscribers: RwLock<HashMap<String, Vec<Arc<EventHandlerFn>>>>,
    processed_idempotency_keys: RwLock<HashSet<String>>,
}

impl EventBus {
    pub fn new() -> Self {
        Self {
            subscribers: RwLock::new(HashMap::new()),
            processed_idempotency_keys: RwLock::new(HashSet::new()),
        }
    }

    pub fn subscribe<F>(&self, event_type: impl Into<String>, handler: F)
    where
        F: Fn(EventEnvelope) -> super::subscriber::EventHandlerFuture + Send + Sync + 'static,
    {
        let mut write = self.subscribers.write().unwrap();
        write
            .entry(event_type.into())
            .or_default()
            .push(Arc::new(Box::new(handler)));
    }

    /// Publishes event with consumer inbox deduplication (EVT-002).
    /// Returns Ok(true) if event was processed; Ok(false) if duplicate delivery was suppressed.
    pub async fn publish_deduplicated(&self, event: EventEnvelope) -> Result<bool, AppError> {
        let key = event.idempotency_key();
        {
            let read = self.processed_idempotency_keys.read().unwrap();
            if read.contains(&key) {
                return Ok(false);
            }
        }

        let handlers = {
            let read = self.subscribers.read().unwrap();
            read.get(&event.event_type).cloned().unwrap_or_default()
        };

        for handler in handlers {
            handler(event.clone()).await?;
        }

        let mut write = self.processed_idempotency_keys.write().unwrap();
        write.insert(key);
        Ok(true)
    }

    pub fn is_event_processed(&self, idempotency_key: &str) -> bool {
        let read = self.processed_idempotency_keys.read().unwrap();
        read.contains(idempotency_key)
    }
}

impl EventPublisher for EventBus {
    fn publish(
        &self,
        event: EventEnvelope,
    ) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>> {
        let handlers = {
            let read = self.subscribers.read().unwrap();
            read.get(&event.event_type).cloned().unwrap_or_default()
        };

        Box::pin(async move {
            for handler in handlers {
                handler(event.clone()).await?;
            }
            Ok(())
        })
    }
}
