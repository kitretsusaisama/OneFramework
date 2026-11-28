//! Unified application bootstrap builder for KELSON (Phase 9 P9.2).
//!
//! Brings together IoC `Container`, `RouteTable`, provider lifecycle, and transactional boot state machine.

use std::sync::{Arc, RwLock};

use crate::container::{Container, InjectionError, Scope, ScopeGuard};
use crate::lifecycle::{validate_transition, ApplicationState};
use crate::plan::RouteTable;
use crate::provider::{ProviderRegistry, ServiceProvider};
use kernel::error::AppError;

/// Fluent application bootstrapper.
pub struct ApplicationBuilder {
    name: String,
    container: Container,
    route_table: RouteTable,
    provider_registry: ProviderRegistry,
}

impl ApplicationBuilder {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            container: Container::new(),
            route_table: RouteTable::new(),
            provider_registry: ProviderRegistry::new(),
        }
    }

    /// Register a singleton service in the IoC container.
    pub fn provide_singleton<T: Send + Sync + 'static>(self, service: T) -> Self {
        self.container.singleton(service);
        self
    }

    /// Add a service provider to be registered and booted in topological dependency order.
    pub fn with_provider<P: ServiceProvider + 'static>(mut self, provider: P) -> Self {
        self.provider_registry.add(Arc::new(provider));
        self
    }

    /// Add an Arc-wrapped service provider.
    pub fn with_provider_arc(mut self, provider: Arc<dyn ServiceProvider>) -> Self {
        self.provider_registry.add(provider);
        self
    }

    /// Bind a planned route table to the application.
    pub fn with_routes(mut self, routes: RouteTable) -> Self {
        self.route_table = routes;
        self
    }

    /// Finalize bootstrap and produce an immutable `ApplicationInstance`.
    ///
    /// Executes transactional provider lifecycle:
    /// 1. Topologically sorts all registered `ServiceProvider`s based on dependencies.
    /// 2. Invokes `register` on all providers in topological order.
    /// 3. Validates container dependency graph and freezes the container.
    /// 4. Creates the `ApplicationInstance`.
    /// 5. Invokes `boot` on all providers with compensating rollback on failure.
    /// 6. Transitions state from `Booting` to `Ready`.
    pub fn build(self) -> Result<ApplicationInstance, AppError> {
        let state = Arc::new(RwLock::new(ApplicationState::Created));

        // Transition: Created -> Configuring
        {
            let mut s = state.write().unwrap();
            validate_transition(*s, ApplicationState::Configuring)?;
            *s = ApplicationState::Configuring;
        }

        let ordered_providers = self.provider_registry.resolve_order()?;

        // Phase 1: Register all providers into the IoC container
        for provider in &ordered_providers {
            provider.register(&self.container)?;
        }

        // Transition: Configuring -> Validating
        {
            let mut s = state.write().unwrap();
            validate_transition(*s, ApplicationState::Validating)?;
            *s = ApplicationState::Validating;
        }

        // Validate IoC graph for cycles
        self.container
            .validate_graph()
            .map_err(|e| AppError::internal(e.to_string()))?;

        // Freeze container to prevent runtime mutation
        self.container.freeze();

        // Transition: Validating -> Booting
        {
            let mut s = state.write().unwrap();
            validate_transition(*s, ApplicationState::Booting)?;
            *s = ApplicationState::Booting;
        }

        let instance = ApplicationInstance {
            name: self.name,
            container: Arc::new(self.container),
            route_table: Arc::new(self.route_table),
            providers: ordered_providers.clone(),
            state: Arc::clone(&state),
        };

        // Phase 2: Boot all providers with compensating rollback on failure
        let mut booted_count = 0;
        for provider in &ordered_providers {
            if let Err(boot_err) = provider.boot(&instance) {
                // Compensating rollback for previously booted providers in reverse order
                for p in ordered_providers[..booted_count].iter().rev() {
                    let _ = p.shutdown(&instance);
                }
                let mut s = state.write().unwrap();
                *s = ApplicationState::Failed;
                return Err(AppError::internal(format!(
                    "Provider '{}' failed to boot (rolled back {} initialized provider(s)): {}",
                    provider.name(),
                    booted_count,
                    boot_err.message
                )));
            }
            booted_count += 1;
        }

        // Transition: Booting -> Ready
        {
            let mut s = state.write().unwrap();
            validate_transition(*s, ApplicationState::Ready)?;
            *s = ApplicationState::Ready;
        }

        Ok(instance)
    }
}

/// A fully initialized, immutable running KELSON application.
#[derive(Clone)]
pub struct ApplicationInstance {
    name: String,
    container: Arc<Container>,
    route_table: Arc<RouteTable>,
    providers: Vec<Arc<dyn ServiceProvider>>,
    state: Arc<RwLock<ApplicationState>>,
}

impl ApplicationInstance {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn container(&self) -> &Arc<Container> {
        &self.container
    }

    pub fn route_table(&self) -> &Arc<RouteTable> {
        &self.route_table
    }

    pub fn providers(&self) -> &[Arc<dyn ServiceProvider>] {
        &self.providers
    }

    /// Read the current application lifecycle state.
    pub fn state(&self) -> ApplicationState {
        *self.state.read().unwrap()
    }

    /// Check if application is ready to accept requests.
    pub fn is_ready(&self) -> bool {
        self.state() == ApplicationState::Ready
    }

    /// Resolve a dependency from the application container.
    pub fn resolve<T: Send + Sync + 'static>(
        &self,
    ) -> Result<Arc<T>, InjectionError> {
        self.container.resolve::<T>()
    }

    /// Create an isolated execution scope for a request.
    pub fn create_scope(&self) -> Scope {
        self.container.create_scope()
    }

    /// Create an RAII ScopeGuard ensuring clean disposal upon scope drop.
    pub fn create_scope_guard(&self) -> ScopeGuard {
        self.container.create_scope_guard()
    }

    /// Stop accepting new work and allow in-flight requests to complete.
    pub fn drain(&self) -> Result<(), AppError> {
        let mut s = self.state.write().unwrap();
        validate_transition(*s, ApplicationState::Draining)?;
        *s = ApplicationState::Draining;
        Ok(())
    }

    /// Perform graceful shutdown, executing provider cleanup in reverse dependency order.
    pub fn shutdown(&self) -> Result<(), AppError> {
        {
            let mut s = self.state.write().unwrap();
            if *s != ApplicationState::Draining && *s != ApplicationState::Ready {
                validate_transition(*s, ApplicationState::Stopping)?;
            }
            *s = ApplicationState::Stopping;
        }

        // Shut down providers in reverse dependency order
        let mut errors = Vec::new();
        for p in self.providers.iter().rev() {
            if let Err(err) = p.shutdown(self) {
                errors.push(err);
            }
        }

        let mut s = self.state.write().unwrap();
        *s = ApplicationState::Stopped;

        if errors.is_empty() {
            Ok(())
        } else {
            Err(AppError::internal(format!(
                "Shutdown completed with {} error(s): {}",
                errors.len(),
                errors
                    .into_iter()
                    .map(|e| e.message)
                    .collect::<Vec<_>>()
                    .join("; ")
            )))
        }
    }
}
