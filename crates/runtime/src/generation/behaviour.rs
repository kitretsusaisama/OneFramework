//! Resolved behaviour owned by a pinned generation (KDEF Wave 3, design 1).
//!
//! A generation pin must govern *behaviour*, not only digest identity. This is
//! the widened snapshot: the resolved route table, configuration tree, feature
//! flag set and policy set that a request reads through its lease. It is
//! immutable once published; a change produces a new generation, never a
//! mutation of a live one.

use crate::routing::RadixRouter;
use std::collections::BTreeMap;

/// Immutable resolved behaviour for one runtime generation.
#[derive(Debug, Clone, Default)]
pub struct ResolvedBehaviour {
    pub router: RadixRouter,
    pub config: BTreeMap<String, String>,
    pub flags: BTreeMap<String, bool>,
    /// Operation (handler id) -> required capability. Absent means public.
    pub policies: BTreeMap<String, String>,
    /// Module name -> enabled for the tenant this generation was resolved for.
    ///
    /// `None` = activation was never configured for this generation (the host
    /// did not resolve it), and the gate is inactive. `Some(map)` = activation
    /// *is* configured; a module absent from the map is **disabled**. The
    /// distinction matters: an operator who enables zero modules must not be
    /// indistinguishable from one who never configured activation at all.
    pub modules: Option<BTreeMap<String, bool>>,
}

impl ResolvedBehaviour {
    pub fn new(router: RadixRouter) -> Self {
        Self {
            router,
            ..Default::default()
        }
    }

    pub fn with_config(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.config.insert(key.into(), value.into());
        self
    }

    pub fn with_flag(mut self, key: impl Into<String>, enabled: bool) -> Self {
        self.flags.insert(key.into(), enabled);
        self
    }

    pub fn with_policy(
        mut self,
        operation: impl Into<String>,
        capability: impl Into<String>,
    ) -> Self {
        self.policies.insert(operation.into(), capability.into());
        self
    }

    pub fn config(&self, key: &str) -> Option<&str> {
        self.config.get(key).map(String::as_str)
    }

    /// Flags fail closed: an unknown flag is disabled.
    pub fn flag(&self, key: &str) -> bool {
        self.flags.get(key).copied().unwrap_or(false)
    }

    pub fn required_capability(&self, operation: &str) -> Option<&str> {
        self.policies.get(operation).map(String::as_str)
    }

    /// Mark activation as configured for this generation and enable one module.
    pub fn with_module(mut self, module: impl Into<String>, enabled: bool) -> Self {
        self.modules
            .get_or_insert_with(BTreeMap::new)
            .insert(module.into(), enabled);
        self
    }

    /// Configure activation wholesale (e.g. from `ModuleActivation::enabled_modules`).
    ///
    /// Every module in `enabled` is on and every other module is off — this is
    /// the form a host builds from durable state for one tenant.
    pub fn with_enabled_modules<I, S>(mut self, enabled: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.modules = Some(
            enabled
                .into_iter()
                .map(|module| (module.into(), true))
                .collect(),
        );
        self
    }

    /// Whether `module` serves for this generation's tenant.
    ///
    /// Activation not configured (`None`) → served: the gate is inactive and the
    /// generation predates per-tenant activation. Configured → only an explicit
    /// `true` serves; an unknown module is disabled (doc §13.4 — tenant scope is
    /// required input, never an optional filter).
    pub fn module_enabled(&self, module: &str) -> bool {
        match &self.modules {
            None => true,
            Some(map) => map.get(module).copied().unwrap_or(false),
        }
    }

    /// Whether this generation pins per-tenant activation at all.
    pub fn activation_configured(&self) -> bool {
        self.modules.is_some()
    }
}

#[cfg(test)]
#[path = "behaviour_activation_tests.rs"]
mod activation_tests;
