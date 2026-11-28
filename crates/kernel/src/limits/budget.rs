//! Resource budgets for requests, workflows, and wasm components.

use super::resource::ResourceKind;
use crate::error::AppError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Resource budget specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceBudget {
    limits: BTreeMap<ResourceKind, u64>,
}

impl ResourceBudget {
    pub fn new() -> Self {
        Self {
            limits: BTreeMap::new(),
        }
    }

    pub fn set_limit(&mut self, kind: ResourceKind, limit: u64) {
        self.limits.insert(kind, limit);
    }

    pub fn limit_for(&self, kind: ResourceKind) -> Option<u64> {
        self.limits.get(&kind).copied()
    }

    pub fn check_usage(&self, kind: ResourceKind, usage: u64) -> Result<(), AppError> {
        if let Some(limit) = self.limit_for(kind) {
            if usage > limit {
                return Err(AppError::new(
                    crate::error::code::CAP_LIMIT_EXCEEDED,
                    format!("Resource limit exceeded for {kind:?}: {usage} > {limit}"),
                    crate::error::classification::ErrorCategory::ResourceExhausted,
                ));
            }
        }
        Ok(())
    }
}

impl Default for ResourceBudget {
    fn default() -> Self {
        Self::new()
    }
}
