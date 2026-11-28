//! Planned service dependency graph.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceGraph {
    pub services: BTreeMap<String, Vec<String>>,
}

impl ServiceGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_dependency(&mut self, service: impl Into<String>, dependency: impl Into<String>) {
        self.services
            .entry(service.into())
            .or_default()
            .push(dependency.into());
    }
}
