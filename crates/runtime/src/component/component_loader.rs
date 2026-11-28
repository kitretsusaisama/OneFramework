//! Component loader discovering and initializing components.

use super::component_instance::{ComponentInstance, ComponentKind};
use kernel::error::AppError;

/// Discovers, validates, and prepares components for execution.
pub struct ComponentLoader;

impl ComponentLoader {
    /// Loads a native component by descriptor.
    pub fn load_native(
        name: impl Into<String>,
        version: impl Into<String>,
    ) -> Result<ComponentInstance, AppError> {
        let instance = ComponentInstance::new(name, ComponentKind::Native, version);
        instance.validate()?;
        Ok(instance)
    }

    /// Loads a WebAssembly component from byte buffer.
    pub fn load_wasm(
        name: impl Into<String>,
        version: impl Into<String>,
        bytes: &[u8],
    ) -> Result<ComponentInstance, AppError> {
        if bytes.is_empty() {
            return Err(AppError::validation("Wasm byte payload cannot be empty"));
        }
        let instance = ComponentInstance::new(name, ComponentKind::WebAssembly, version);
        instance.validate()?;
        Ok(instance)
    }
}
