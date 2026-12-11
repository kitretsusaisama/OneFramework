//! Echo module: returns input unchanged. Phase 5 third-party module proof.
//!
//! This is the smallest module that exercises the ADR 0020 seam end to end
//! using the `kelson-module-sdk`. It depends only on the SDK (and its
//! transitive contract crates) — never on kernel internals — so it can be
//! built, versioned and activated independently of the kernel.

use std::sync::Arc;

use eghil_context::ExecutionContext;
use eghil_execution::{BoxFuture, ExecutionPlan, ExecutionUnit, OperationHandler};
use eghil_foundation::{AppError, ExecutionProfileKind, OperationId};
use serde_json::{json, Value};

pub const OP_ECHO: &str = "echo.echo";

/// Echo handler: returns the input unchanged.
pub struct EchoHandler {
    plan: ExecutionPlan,
}

impl Default for EchoHandler {
    fn default() -> Self {
        Self::new()
    }
}

impl EchoHandler {
    pub fn new() -> Self {
        let mut plan = ExecutionPlan::new(
            OperationId::from_static(OP_ECHO),
            ExecutionProfileKind::Read,
        );
        // Public route: anonymous callers reach it.
        plan.authorization.required = false;
        Self { plan }
    }
}

impl OperationHandler for EchoHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        _ctx: Arc<ExecutionContext>,
        input: Value,
        _unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<Value, AppError>> {
        let outcome: Result<Value, AppError> = Ok(json!({
            "echo": input,
            "module": "echo",
            "version": "0.1.0",
        }));
        Box::pin(async move { outcome })
    }
}

/// All operation handlers of this module.
pub fn build_handlers() -> Vec<Arc<dyn OperationHandler>> {
    vec![Arc::new(EchoHandler::new())]
}

/// The manifest this guest declares.
const MANIFEST_JSON: &str = r#"{"module":{"name":"echo","version":"0.1.0","maturity":"L0","plane":"tenant","description":"Echo module: returns input unchanged (Phase 5 proof)","api":1},"capabilities":{"echo":{"profile":"READ","inputs":["message"]}},"dependencies":{"contracts":[]},"routes":[{"method":"GET","path":"/api/v1/echo","operation":"echo","capability":"echo","name":"echo","public":true}]}"#;

eghil_module_sdk::guest_entry! {
    manifest: MANIFEST_JSON,
    handlers: build_handlers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echo_handler_plan() {
        let h = EchoHandler::new();
        assert_eq!(h.plan.operation.as_str(), "echo.echo");
    }

    #[test]
    fn build_handlers_returns_one() {
        let handlers = build_handlers();
        assert_eq!(handlers.len(), 1);
    }

    #[test]
    fn manifest_json_parses() {
        // The manifest must be valid JSON.
        let v: serde_json::Value = serde_json::from_str(MANIFEST_JSON).unwrap();
        assert_eq!(v["module"]["name"], "echo");
        assert_eq!(v["module"]["version"], "0.1.0");
    }
}
