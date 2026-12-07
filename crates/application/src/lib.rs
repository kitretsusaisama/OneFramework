//! # KELSON Application DI kernel
//!
//! The application-facing service container: singleton / scoped / transient
//! lifetimes, tenant-bound scopes, cycle detection and RAII scope disposal.
//!
//! The container is **owned and booted by `keel_application_host`** — that is
//! where it is created, seeded by providers and frozen. This crate holds the
//! types only; it has no boot path of its own.
//!
//! Subsystems that used to live here (manifests, module traits, plans, a
//! second lifecycle engine, a unit-of-work coordinator) duplicated
//! implementations that are already on the production path — `keel-registry`
//! for manifests/plans, `keel-lifecycle` for providers, and the engine's
//! `ExecutionBackend` for transactional outbox writes. They were removed
//! rather than left growable; see
//! `docs/superpowers/specs/2026-12-07-l16-application-platform-reconciliation.md` §3.

pub mod container;
pub mod outbox;

pub use container::{Container, InjectionError, Lifetime, Scope, ScopeGuard};
pub use outbox::{OutboxSink, TransactionalOutboxCoordinator, UnitOfWorkContext};