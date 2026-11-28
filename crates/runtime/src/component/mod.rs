//! Component abstractions, loading, and registries.

pub mod component_instance;
pub mod component_loader;
pub mod component_registry;

pub use component_instance::{ComponentInstance, ComponentKind};
pub use component_loader::ComponentLoader;
pub use component_registry::ComponentRegistry;
