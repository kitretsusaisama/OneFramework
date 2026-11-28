//! Module resolution, dependency topology sorting, and composition.

pub mod composer;
pub mod dependency_resolver;
pub mod module_resolver;

pub use composer::Composer;
pub use dependency_resolver::DependencyResolver;
pub use module_resolver::ModuleResolver;
