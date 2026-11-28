//! Planned application route table.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedRoute {
    pub method: String,
    pub path: String,
    pub module: String,
}

impl PlannedRoute {
    pub fn new(
        method: impl Into<String>,
        path: impl Into<String>,
        module: impl Into<String>,
    ) -> Self {
        Self {
            method: method.into(),
            path: path.into(),
            module: module.into(),
        }
    }
}

/// A planned collection of application routes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteTable {
    pub routes: Vec<PlannedRoute>,
}

impl RouteTable {
    pub fn new() -> Self {
        Self { routes: Vec::new() }
    }

    pub fn add(
        &mut self,
        method: impl Into<String>,
        path: impl Into<String>,
        module: impl Into<String>,
    ) {
        self.routes.push(PlannedRoute::new(method, path, module));
    }

    pub fn len(&self) -> usize {
        self.routes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.routes.is_empty()
    }
}
