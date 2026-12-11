//! Module provider: binds the Orders store to the framework `ModelStore` port
//! (registered by the Platform phase) and registers the route-binding resolver
//! and row probe when the host provides those registries. Tracks the module
//! lifecycle (Discovered -> Validated -> Registered -> Initialized -> Ready).
//!
//! Unlike the appointments module, Orders seals nothing at rest (customer email
//! is `sensitive` for log/projection redaction, not a PHI column), so there is no
//! sealer boot requirement here.

use std::sync::{Arc, Mutex};

use eghil_lifecycle::{BootError, ModuleState, Phase, Provider, ServiceRegistry};
use eghil_models::{ModelStoreRef, ProbeRegistryRef, RouteBindingsRef, StoreProbe};

use crate::binding::OrderBindingResolver;
use crate::model::order_model;
use crate::store::OrderStore;

pub struct ModuleProvider {
    state: Mutex<ModuleState>,
}

impl ModuleProvider {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(ModuleState::Discovered),
        }
    }

    pub fn state(&self) -> ModuleState {
        *self.state.lock().unwrap()
    }
}

impl Default for ModuleProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl Provider for ModuleProvider {
    fn name(&self) -> &str {
        "module.orders"
    }

    fn phase(&self) -> Phase {
        Phase::Modules
    }

    fn init(&self, registry: &mut ServiceRegistry) -> Result<(), BootError> {
        *self.state.lock().unwrap() = ModuleState::Validated;
        let backend = registry.get::<ModelStoreRef>()?;
        let store = Arc::new(OrderStore::new(backend.0.clone()));
        registry.insert("module.orders.store", store.clone())?;
        *self.state.lock().unwrap() = ModuleState::Registered;

        if let Ok(bindings) = registry.get::<RouteBindingsRef>() {
            bindings
                .0
                .register(Arc::new(OrderBindingResolver::new(store.clone())));
        }
        if let Ok(probes) = registry.get::<ProbeRegistryRef>() {
            probes
                .0
                .register(Arc::new(StoreProbe::new(order_model(), backend.0.clone())));
        }

        *self.state.lock().unwrap() = ModuleState::Initialized;
        *self.state.lock().unwrap() = ModuleState::Ready;
        Ok(())
    }
}
