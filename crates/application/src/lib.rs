//! # KELSON Application Composition
//!
//! Purpose: Application manifests, composition, module resolution, and application plans (ADR 0051).
//!
//! Subsystems:
//! - Manifests: application, module, and dependency manifest parsing.
//! - Composition: module resolution, dependency topology sorting, and composer.
//! - Plan: compiled application plan, planned routes, and service dependency graph.
//! - Modules: application module traits and lifecycle hooks.

pub mod app;
pub mod composition;
pub mod container;
pub mod lifecycle;
pub mod manifest;
pub mod modules;
pub mod outbox;
pub mod plan;
pub mod provider;
pub mod sdk;
pub mod validation;

// Top-level re-exports
pub use app::{ApplicationBuilder, ApplicationInstance};
pub use composition::{Composer, DependencyResolver, ModuleResolver};
pub use container::{Container, InjectionError, Lifetime, Scope, ScopeGuard};
pub use lifecycle::{
    validate_transition, ApplicationLifecycle, ApplicationState, Compensator,
    LifecycleTransitionError, TransactionalBootCoordinator,
};
pub use manifest::{ApplicationManifest, DependencyManifest, ModuleManifest};
pub use modules::{Module, ModuleContext, ModuleLifecycle};
pub use outbox::{OutboxSink, TransactionalOutboxCoordinator, UnitOfWorkContext};
pub use plan::{ApplicationPlan, PlannedRoute, RouteTable, ServiceGraph};
pub use provider::{ProviderRegistry, ServiceProvider};
pub use sdk::{KelsonClient, SdkConfig, SdkError, TenantClient};
pub use validation::{FieldViolation, Rules, Validate, ValidationError};
