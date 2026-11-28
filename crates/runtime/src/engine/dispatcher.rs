//! Command, query, and job dispatcher.

use super::execution_context::RuntimeInvocationContext;
use kernel::error::AppError;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type HandlerFuture = Pin<Box<dyn Future<Output = Result<serde_json::Value, AppError>> + Send>>;
pub type HandlerFn =
    Box<dyn Fn(Arc<RuntimeInvocationContext>, serde_json::Value) -> HandlerFuture + Send + Sync>;

/// Dispatches typed commands and queries to registered handler functions.
#[derive(Default)]
pub struct Dispatcher {
    handlers: HashMap<String, Arc<HandlerFn>>,
}

impl Dispatcher {
    pub fn new() -> Self {
        Self {
            handlers: HashMap::new(),
        }
    }

    /// Registers a handler for a named operation.
    pub fn register<F>(&mut self, operation: impl Into<String>, handler: F)
    where
        F: Fn(Arc<RuntimeInvocationContext>, serde_json::Value) -> HandlerFuture
            + Send
            + Sync
            + 'static,
    {
        self.handlers
            .insert(operation.into(), Arc::new(Box::new(handler)));
    }

    /// Dispatches an operation payload with the given execution context.
    pub async fn dispatch(
        &self,
        operation: &str,
        ctx: Arc<RuntimeInvocationContext>,
        payload: serde_json::Value,
    ) -> Result<serde_json::Value, AppError> {
        let handler = self
            .handlers
            .get(operation)
            .ok_or_else(|| AppError::not_found(format!("Operation not registered: {operation}")))?;
        handler(ctx, payload).await
    }
}
