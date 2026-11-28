//! Type-safe Inversion of Control (IoC) Service Container (P9.3).
//! Supports Singleton, Scoped, and Transient lifetimes with cycle detection and RAII ScopeGuard.

use kernel::identity::TenantId;
use std::any::{Any, TypeId};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use thiserror::Error;

/// Classification of dependency injection failures.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum InjectionError {
    #[error("Service not found in container: {0}")]
    NotFound(String),
    #[error("Failed to downcast service: {0}")]
    TypeMismatch(String),
    #[error("Circular dependency detected: {0}")]
    CircularDependency(String),
    #[error("Factory error during resolution: {0}")]
    FactoryError(String),
    #[error("Container is frozen; cannot modify registrations after boot")]
    ContainerFrozen,
    #[error("Tenant context mismatch: expected {expected}, found {actual}")]
    TenantMismatch { expected: String, actual: String },
}

/// Service lifetime tiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lifetime {
    Singleton,
    Scoped,
    Transient,
}

type ServiceFactory =
    Arc<dyn Fn(&Scope) -> Result<Arc<dyn Any + Send + Sync>, InjectionError> + Send + Sync>;

/// Thread-safe Inversion of Control container for application services.
#[derive(Default)]
pub struct Container {
    singletons: RwLock<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
    factories: RwLock<HashMap<TypeId, (Lifetime, ServiceFactory)>>,
    dependencies: RwLock<BTreeMap<TypeId, Vec<TypeId>>>,
    type_names: RwLock<HashMap<TypeId, &'static str>>,
    frozen: AtomicBool,
}

impl Container {
    /// Creates a new empty service container.
    pub fn new() -> Self {
        Self::default()
    }

    /// Freezes the container after boot, preventing further runtime mutations.
    pub fn freeze(&self) {
        self.frozen.store(true, Ordering::SeqCst);
    }

    /// Checks if the container is currently frozen.
    pub fn is_frozen(&self) -> bool {
        self.frozen.load(Ordering::SeqCst)
    }

    /// Registers a concrete singleton instance.
    pub fn singleton<T: Send + Sync + 'static>(&self, instance: T) {
        if self.is_frozen() {
            panic!("Cannot register singleton after container is frozen");
        }
        let type_id = TypeId::of::<T>();
        self.singletons
            .write()
            .unwrap()
            .insert(type_id, Arc::new(instance));
        self.type_names
            .write()
            .unwrap()
            .insert(type_id, std::any::type_name::<T>());
    }

    /// Try registering a concrete singleton instance.
    pub fn try_singleton<T: Send + Sync + 'static>(
        &self,
        instance: T,
    ) -> Result<(), InjectionError> {
        if self.is_frozen() {
            return Err(InjectionError::ContainerFrozen);
        }
        self.singleton(instance);
        Ok(())
    }

    /// Registers an existing Arc-wrapped singleton instance.
    pub fn singleton_arc<T: Send + Sync + 'static>(&self, instance: Arc<T>) {
        if self.is_frozen() {
            panic!("Cannot register singleton_arc after container is frozen");
        }
        let type_id = TypeId::of::<T>();
        self.singletons.write().unwrap().insert(type_id, instance);
        self.type_names
            .write()
            .unwrap()
            .insert(type_id, std::any::type_name::<T>());
    }

    /// Registers a scoped factory, instantiated once per request `Scope`.
    pub fn scoped<T: Send + Sync + 'static, F>(&self, factory: F)
    where
        F: Fn(&Scope) -> Result<T, InjectionError> + Send + Sync + 'static,
    {
        if self.is_frozen() {
            panic!("Cannot register scoped factory after container is frozen");
        }
        let type_id = TypeId::of::<T>();
        let wrapped_factory: ServiceFactory = Arc::new(move |scope| {
            factory(scope).map(|val| Arc::new(val) as Arc<dyn Any + Send + Sync>)
        });
        self.factories
            .write()
            .unwrap()
            .insert(type_id, (Lifetime::Scoped, wrapped_factory));
        self.type_names
            .write()
            .unwrap()
            .insert(type_id, std::any::type_name::<T>());
    }

    /// Registers a transient factory, instantiated fresh on every resolution.
    pub fn transient<T: Send + Sync + 'static, F>(&self, factory: F)
    where
        F: Fn(&Scope) -> Result<T, InjectionError> + Send + Sync + 'static,
    {
        if self.is_frozen() {
            panic!("Cannot register transient factory after container is frozen");
        }
        let type_id = TypeId::of::<T>();
        let wrapped_factory: ServiceFactory = Arc::new(move |scope| {
            factory(scope).map(|val| Arc::new(val) as Arc<dyn Any + Send + Sync>)
        });
        self.factories
            .write()
            .unwrap()
            .insert(type_id, (Lifetime::Transient, wrapped_factory));
        self.type_names
            .write()
            .unwrap()
            .insert(type_id, std::any::type_name::<T>());
    }

    /// Declares a dependency edge between consumer and required provider for cycle checking.
    pub fn declare_dependency<Consumer: 'static, Provider: 'static>(&self) {
        if self.is_frozen() {
            panic!("Cannot declare dependencies after container is frozen");
        }
        let consumer_id = TypeId::of::<Consumer>();
        let provider_id = TypeId::of::<Provider>();

        let mut deps = self.dependencies.write().unwrap();
        deps.entry(consumer_id).or_default().push(provider_id);

        let mut names = self.type_names.write().unwrap();
        names.insert(consumer_id, std::any::type_name::<Consumer>());
        names.insert(provider_id, std::any::type_name::<Provider>());
    }

    /// Checks whether a service is registered in the container (singleton or factory).
    pub fn has<T: 'static>(&self) -> bool {
        let type_id = TypeId::of::<T>();
        self.singletons.read().unwrap().contains_key(&type_id)
            || self.factories.read().unwrap().contains_key(&type_id)
    }

    /// Resolves a singleton service from the container root.
    pub fn resolve<T: Send + Sync + 'static>(&self) -> Result<Arc<T>, InjectionError> {
        let type_id = TypeId::of::<T>();
        let map = self.singletons.read().unwrap();
        let any_arc = map
            .get(&type_id)
            .ok_or_else(|| InjectionError::NotFound(std::any::type_name::<T>().to_string()))?;

        any_arc
            .clone()
            .downcast::<T>()
            .map_err(|_| InjectionError::TypeMismatch(std::any::type_name::<T>().to_string()))
    }

    /// Creates an execution scope for request-isolated services.
    pub fn create_scope(self: &Arc<Self>) -> Scope {
        Scope {
            container: Arc::clone(self),
            tenant_id: None,
            scoped_instances: RwLock::new(HashMap::new()),
        }
    }

    /// Creates an execution scope with an explicit tenant binding.
    pub fn create_tenant_scope(self: &Arc<Self>, tenant: TenantId) -> Scope {
        Scope {
            container: Arc::clone(self),
            tenant_id: Some(tenant),
            scoped_instances: RwLock::new(HashMap::new()),
        }
    }

    /// Creates an RAII guard for the execution scope.
    pub fn create_scope_guard(self: &Arc<Self>) -> ScopeGuard {
        ScopeGuard::new(self.create_scope())
    }

    /// Validates the declared dependency graph at boot time, asserting zero circular dependencies.
    pub fn validate_graph(&self) -> Result<(), InjectionError> {
        let deps = self.dependencies.read().unwrap();
        let names = self.type_names.read().unwrap();

        let mut visited = HashSet::new();
        let mut rec_stack = HashSet::new();

        for &node in deps.keys() {
            if !visited.contains(&node) {
                let mut path = Vec::new();
                if self.check_cycle(node, &deps, &names, &mut visited, &mut rec_stack, &mut path) {
                    let formatted_path = path
                        .iter()
                        .map(|id| names.get(id).copied().unwrap_or("Unknown"))
                        .collect::<Vec<_>>()
                        .join(" -> ");
                    return Err(InjectionError::CircularDependency(formatted_path));
                }
            }
        }

        Ok(())
    }

    fn check_cycle(
        &self,
        node: TypeId,
        deps: &BTreeMap<TypeId, Vec<TypeId>>,
        names: &HashMap<TypeId, &'static str>,
        visited: &mut HashSet<TypeId>,
        rec_stack: &mut HashSet<TypeId>,
        path: &mut Vec<TypeId>,
    ) -> bool {
        visited.insert(node);
        rec_stack.insert(node);
        path.push(node);

        if let Some(neighbors) = deps.get(&node) {
            for &neighbor in neighbors {
                if !visited.contains(&neighbor) {
                    if self.check_cycle(neighbor, deps, names, visited, rec_stack, path) {
                        return true;
                    }
                } else if rec_stack.contains(&neighbor) {
                    path.push(neighbor);
                    return true;
                }
            }
        }

        rec_stack.remove(&node);
        path.pop();
        false
    }
}

/// Request-scoped container instance.
pub struct Scope {
    container: Arc<Container>,
    tenant_id: Option<TenantId>,
    scoped_instances: RwLock<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
}

impl Scope {
    /// Bind a specific TenantId to this execution scope.
    pub fn with_tenant(mut self, tenant_id: TenantId) -> Self {
        self.tenant_id = Some(tenant_id);
        self
    }

    /// Return the tenant bound to this scope, if any.
    pub fn tenant_id(&self) -> Option<&TenantId> {
        self.tenant_id.as_ref()
    }

    /// Resolves a service within this scope.
    /// - Singletons resolve from container root.
    /// - Scoped services resolve from this scope (cached per scope).
    /// - Transient services execute factory fresh on every call.
    pub fn resolve<T: Send + Sync + 'static>(&self) -> Result<Arc<T>, InjectionError> {
        let type_id = TypeId::of::<T>();

        // 1. Check container singletons first
        if let Ok(singleton) = self.container.resolve::<T>() {
            return Ok(singleton);
        }

        // 2. Check scoped instances cache
        {
            let scoped = self.scoped_instances.read().unwrap();
            if let Some(instance) = scoped.get(&type_id) {
                return instance.clone().downcast::<T>().map_err(|_| {
                    InjectionError::TypeMismatch(std::any::type_name::<T>().to_string())
                });
            }
        }

        // 3. Check registered factories
        let factory_info = {
            let factories = self.container.factories.read().unwrap();
            factories.get(&type_id).cloned()
        };

        if let Some((lifetime, factory)) = factory_info {
            let instance = factory(self)?;
            let downcasted = instance.clone().downcast::<T>().map_err(|_| {
                InjectionError::TypeMismatch(std::any::type_name::<T>().to_string())
            })?;

            if lifetime == Lifetime::Scoped {
                self.scoped_instances
                    .write()
                    .unwrap()
                    .insert(type_id, instance);
            }

            return Ok(downcasted);
        }

        Err(InjectionError::NotFound(
            std::any::type_name::<T>().to_string(),
        ))
    }

    /// Access the underlying container.
    pub fn container(&self) -> &Container {
        &self.container
    }

    /// Clear all scoped instances.
    pub fn clear(&self) {
        self.scoped_instances.write().unwrap().clear();
    }
}

/// RAII Guard wrapper around a `Scope` ensuring deterministic drop of request-scoped resources.
pub struct ScopeGuard {
    scope: Option<Scope>,
}

impl ScopeGuard {
    pub fn new(scope: Scope) -> Self {
        Self { scope: Some(scope) }
    }

    pub fn into_inner(mut self) -> Scope {
        self.scope.take().expect("ScopeGuard already consumed")
    }
}

impl Deref for ScopeGuard {
    type Target = Scope;

    fn deref(&self) -> &Self::Target {
        self.scope.as_ref().expect("ScopeGuard accessed after drop")
    }
}

impl DerefMut for ScopeGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.scope.as_mut().expect("ScopeGuard accessed after drop")
    }
}

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        if let Some(scope) = self.scope.take() {
            scope.clear();
        }
    }
}
