//! # keel-adapter-kit
//! Shared provider-agnostic adapter support:
//! - strict, versioned infrastructure operation and capability contracts;
//! - explicit configure/start/readiness/health/drain/close lifecycle;
//! - operation-aware retry decisions, a shared retry budget, circuit breaker
//!   and fail-fast bulkhead;
//! - monotonic credential generations with redacted diagnostic handles;
//! - deterministic conformance evidence that never treats declarations as passes.

pub mod bridge;
pub mod conformance;
pub mod contract;
pub mod credentials;
pub mod host;
pub mod lifecycle;
pub mod manifest;
pub mod registry;
pub mod resilience;
pub mod runtime;
pub mod seeders;

pub use host::{AdapterHostShutdownReport, AdapterHostState, AdapterHostSupervisor};
pub use registry::{CapabilityRegistry, ProviderRef};
pub use lifecycle::{
    AdapterLifecycle, AdapterLifecycleController, AdapterState, DrainReport, HealthReport,
    HealthStatus, LifecycleDeadlines, ReadinessReport,
};
pub use runtime::{
    AdapterExecutionError, AdapterOperationRuntime, AdapterRuntimeEvent, AdapterRuntimeEventKind,
    AdapterRuntimeObserver, AdapterRuntimeRejection, AttemptContext, OperationFailure,
};
