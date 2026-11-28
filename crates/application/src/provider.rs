//! Service Provider lifecycle for modular application composition (P6.2).
//!
//! Provides two-phase initialization (`register` then `boot`) with
//! Kahn's algorithm topological sorting and circular dependency detection.

use crate::app::ApplicationInstance;
use crate::container::Container;
use kernel::error::AppError;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// A ServiceProvider registers bindings into the IoC Container and executes boot logic.
pub trait ServiceProvider: Send + Sync {
    /// Unique provider identifier (e.g. "auth", "database", "events").
    fn name(&self) -> &str;

    /// Provider dependencies that must be registered and booted prior to this provider.
    fn dependencies(&self) -> Vec<&str> {
        Vec::new()
    }

    /// Register bindings, factories, and singletons into the IoC container.
    fn register(&self, container: &Container) -> Result<(), AppError> {
        let _ = container;
        Ok(())
    }

    /// Post-registration hook executed after all providers are registered.
    fn boot(&self, app: &ApplicationInstance) -> Result<(), AppError> {
        let _ = app;
        Ok(())
    }

    /// Graceful shutdown hook executed in reverse topological order during application termination.
    fn shutdown(&self, app: &ApplicationInstance) -> Result<(), AppError> {
        let _ = app;
        Ok(())
    }
}

/// Registry that orders and manages service providers.
#[derive(Default)]
pub struct ProviderRegistry {
    providers: Vec<Arc<dyn ServiceProvider>>,
}

impl ProviderRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, provider: Arc<dyn ServiceProvider>) {
        self.providers.push(provider);
    }

    pub fn is_empty(&self) -> bool {
        self.providers.is_empty()
    }

    pub fn len(&self) -> usize {
        self.providers.len()
    }

    /// Computes the topological order of service providers based on dependencies.
    /// Rejects circular dependencies with ERR_CIRCULAR_PROVIDER_DEPENDENCY.
    pub fn resolve_order(&self) -> Result<Vec<Arc<dyn ServiceProvider>>, AppError> {
        if self.providers.is_empty() {
            return Ok(Vec::new());
        }

        let mut name_to_provider: HashMap<&str, Arc<dyn ServiceProvider>> = HashMap::new();
        let mut in_degree: HashMap<&str, usize> = HashMap::new();
        let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();

        for p in &self.providers {
            let name = p.name();
            if name_to_provider.insert(name, p.clone()).is_some() {
                return Err(AppError::conflict(format!(
                    "Duplicate provider registered with name '{name}'"
                )));
            }
            in_degree.insert(name, 0);
            adj.insert(name, Vec::new());
        }

        for p in &self.providers {
            let consumer = p.name();
            for dep in p.dependencies() {
                if !name_to_provider.contains_key(dep) {
                    return Err(AppError::not_found(format!(
                        "Provider '{consumer}' requires missing dependency '{dep}'"
                    )));
                }
                adj.get_mut(dep).unwrap().push(consumer);
                *in_degree.get_mut(consumer).unwrap() += 1;
            }
        }

        // Kahn's algorithm with deterministic tie-breaking (sorted by name)
        let mut zero_deg: Vec<&str> = in_degree
            .iter()
            .filter(|(_, &deg)| deg == 0)
            .map(|(&name, _)| name)
            .collect();
        zero_deg.sort_unstable();

        let mut queue: VecDeque<&str> = VecDeque::from(zero_deg);
        let mut ordered_names = Vec::new();
        while let Some(name) = queue.pop_front() {
            ordered_names.push(name);
            if let Some(dependents) = adj.get(name) {
                let mut newly_ready = Vec::new();
                for &dependent in dependents {
                    let deg = in_degree.get_mut(dependent).unwrap();
                    *deg -= 1;
                    if *deg == 0 {
                        newly_ready.push(dependent);
                    }
                }
                newly_ready.sort_unstable();
                queue.extend(newly_ready);
            }
        }

        if ordered_names.len() != self.providers.len() {
            return Err(AppError::conflict(
                "ERR_CIRCULAR_PROVIDER_DEPENDENCY: Circular dependency detected among ServiceProviders",
            ));
        }

        let ordered = ordered_names
            .into_iter()
            .map(|name| name_to_provider[name].clone())
            .collect();

        Ok(ordered)
    }
}
