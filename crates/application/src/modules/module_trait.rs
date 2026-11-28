//! Base trait implemented by application domain modules.

use super::module_context::ModuleContext;
use super::module_lifecycle::ModuleLifecycle;
use kernel::error::AppError;

pub trait Module: ModuleLifecycle {
    fn name(&self) -> &str;
    fn version(&self) -> &str;
    fn handle(
        &self,
        ctx: &ModuleContext,
        action: &str,
        payload: serde_json::Value,
    ) -> Result<serde_json::Value, AppError>;
}
