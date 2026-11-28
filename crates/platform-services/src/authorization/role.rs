//! Role definitions containing sets of permissions.

use super::permission::Permission;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Named role bundling permissions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Role {
    pub name: String,
    pub permissions: BTreeSet<Permission>,
}

impl Role {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            permissions: BTreeSet::new(),
        }
    }

    pub fn with_permission(mut self, perm: Permission) -> Self {
        self.permissions.insert(perm);
        self
    }

    pub fn allows(&self, perm: &Permission) -> bool {
        self.permissions.contains(perm)
    }
}
