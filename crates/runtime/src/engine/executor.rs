//! Central execution engine executing requests, commands, and operations.

use super::dispatcher::Dispatcher;
use super::execution_context::RuntimeInvocationContext;
use kernel::error::AppError;
use std::sync::Arc;

/// Central runtime execution coordinator.
pub struct Executor {
    dispatcher: Arc<Dispatcher>,
}

impl Executor {
    pub fn new(dispatcher: Arc<Dispatcher>) -> Self {
        Self { dispatcher }
    }

    /// Executes an operation inside an execution context.
    pub async fn execute(
        &self,
        operation: &str,
        ctx: RuntimeInvocationContext,
        payload: serde_json::Value,
    ) -> Result<serde_json::Value, AppError> {
        let ctx = Arc::new(ctx);
        self.dispatcher.dispatch(operation, ctx, payload).await
    }
}
