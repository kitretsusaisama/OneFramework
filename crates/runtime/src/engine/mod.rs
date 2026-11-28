//! Core execution engine, dispatcher, and execution context.

pub mod dispatcher;
pub mod execution_context;
pub mod executor;

pub use dispatcher::Dispatcher;
pub use execution_context::RuntimeInvocationContext;

/// Deprecated compatibility alias for the former runtime-local context name.
#[deprecated(note = "use RuntimeInvocationContext; this is not the host ExecutionContext envelope")]
pub type ExecutionContext = RuntimeInvocationContext;
pub use executor::Executor;
