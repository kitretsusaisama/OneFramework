//! # eghil-adapter-kit
//! Shared provider-agnostic adapter support:
//! - strict, versioned infrastructure operation and capability contracts;
//! - explicit configure/start/readiness/health/drain/close lifecycle;
//! - operation-aware retry decisions, a shared retry budget, circuit breaker
//!   and fail-fast bulkhead;
//! - monotonic credential generations with redacted diagnostic handles;
//! - deterministic conformance evidence that never treats declarations as passes.

// `result_large_err`: `AppError` is the framework's rich by-value error context
// (see crates/kernel/src/lib.rs). Boxing it would churn every adapter signature.
#![allow(clippy::result_large_err)]

pub mod bridge;
pub mod conformance;
pub mod contract;
pub mod credentials;
pub mod host;
pub mod lifecycle;
pub mod manifest;
pub mod resilience;
pub mod runtime;
pub mod seeders;

pub use host::{AdapterHostShutdownReport, AdapterHostState, AdapterHostSupervisor};
pub use lifecycle::{
    AdapterLifecycle, AdapterLifecycleController, AdapterState, DrainReport, HealthReport,
    HealthStatus, LifecycleDeadlines, ReadinessReport,
};
pub use runtime::{
    AdapterExecutionError, AdapterOperationRuntime, AdapterRuntimeEvent, AdapterRuntimeEventKind,
    AdapterRuntimeObserver, AdapterRuntimeRejection, AttemptContext, OperationFailure,
};
