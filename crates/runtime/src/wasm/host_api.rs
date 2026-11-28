//! Host API trait provided to WebAssembly components.

use kernel::error::AppError;
use kernel::identity::TenantId;

/// Capabilities provided by the host environment to guest WebAssembly components.
pub trait HostApi: Send + Sync {
    /// Returns the active tenant identifier.
    fn current_tenant(&self) -> TenantId;

    /// Logs a message to the host structured logging pipeline.
    fn log(&self, level: &str, message: &str);

    /// Dispatches a capability invocation.
    fn invoke_capability(&self, capability: &str, payload: &[u8]) -> Result<Vec<u8>, AppError>;
}
