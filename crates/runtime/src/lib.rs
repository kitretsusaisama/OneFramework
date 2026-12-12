//! # EGHIL Runtime Engine
//!
//! Purpose: Execute applications safely, consistently, and deterministically (ADR 0051).
//!
//! Responsibilities:
//! - Request, command, and query execution.
//! - Immutable generation management and generation leases.
//! - Sandboxed WebAssembly component execution (Wasmtime =36.0.19).
//! - Background job execution under generation leases.

// `result_large_err`: same reasoning as `crates/kernel/src/lib.rs`. `AppError`
// is the framework's rich, by-value error context and a public API contract;
// boxing it would change every signature downstream to save a cold-path copy.
#![allow(clippy::result_large_err)]

pub mod agent;
pub mod component;
pub mod engine;
pub mod generation;
pub mod job;
pub mod query;
pub mod request;
pub mod routing;
pub mod serving;
pub mod wasm;

// Top-level re-exports
pub use agent::{
    AgentCheckpoint, AgentExecution, AgentExecutionError, AgentExecutionState, CheckpointError,
};
pub use component::{ComponentInstance, ComponentKind, ComponentLoader, ComponentRegistry};
#[allow(deprecated)]
pub use engine::ExecutionContext;
pub use engine::{Dispatcher, Executor, RuntimeInvocationContext};
pub use generation::{
    ActivationSet, ActiveGeneration, AuthoritativeCommitPoint, DurableGenerationCoordinator,
    EpochRegistry, Generation, GenerationError, GenerationLease, GenerationRegistry,
    GenerationState, RequestLease, ResolvedBehaviour,
};
pub use job::{JobDescriptor, JobExecutor, JobScheduler};
pub use query::{
    JoinType, LogicalPlan, QueryContext, QueryOptimizer, QueryResourceBudget, QueryResourceTracker,
    QueryValidator,
};
pub use request::{
    NormalizerConfig, RateLimitConfig, RateLimitReceipt, RateLimiter, RequestContext,
    RequestNormalizer, RequestPipeline, RequestScope,
};
pub use routing::{Param, RadixRouter, RouteGroup, RouteMatch, RouteSnapshot};
pub use serving::{
    ResponseBody, ServingActivation, ServingPlane, ServingRequest, ServingResponse,
    VerifiedPrincipal,
};
pub use wasm::{
    ExtensionGovernanceEngine, ExtensionGovernanceError, ExtensionManifest, HostApi,
    ValidatedExtension, WasmEngine, WasmGuestContext, WasmResourceLimits, WasmSandbox,
    CURRENT_HOST_ABI_VERSION,
};
