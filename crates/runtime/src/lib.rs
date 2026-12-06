//! # KELSON Runtime Engine
//!
//! Purpose: Execute applications safely, consistently, and deterministically (ADR 0051).
//!
//! Responsibilities:
//! - Request, command, and query execution.
//! - Immutable generation management and generation leases.
//! - Sandboxed WebAssembly component execution (Wasmtime =36.0.19).
//! - Background job execution under generation leases.

pub mod agent;
pub mod component;
pub mod engine;
pub mod generation;
pub mod job;
pub mod query;
pub mod request;
pub mod routing;
pub mod serving;
pub mod supervisor;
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
    PrincipalIssuer, ResponseBody, ServingActivation, ServingPlane, ServingRequest,
    ServingResponse, VerifiedPrincipal,
};
pub use wasm::{
    ExtensionGovernanceEngine, ExtensionGovernanceError, ExtensionManifest, HostApi,
    ValidatedExtension, WasmEngine, WasmGuestContext, WasmResourceLimits, WasmSandbox,
    CURRENT_HOST_ABI_VERSION,
};
