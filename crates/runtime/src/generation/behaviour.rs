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
}
