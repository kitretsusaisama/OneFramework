//! Registry of all available components in the current runtime generation.

use super::component_instance::ComponentInstance;
use kernel::error::AppError;
use std::collections::HashMap;
use std::sync::RwLock;

/// Thread-safe registry of active components.
#[derive(Default)]
pub struct ComponentRegistry {
    components: RwLock<HashMap<String, ComponentInstance>>,
}

impl ComponentRegistry {
    pub fn new() -> Self {
        Self {
            components: RwLock::new(HashMap::new()),
        }
    }

    pub fn register(&self, instance: ComponentInstance) -> Result<(), AppError> {
        instance.validate()?;
        let mut write_guard = self.components.write().unwrap();
        write_guard.insert(instance.name.clone(), instance);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<ComponentInstance> {
        let read_guard = self.components.read().unwrap();
        read_guard.get(name).cloned()
    }

    pub fn list(&self) -> Vec<ComponentInstance> {
        let read_guard = self.components.read().unwrap();
        read_guard.values().cloned().collect()
    }
}
