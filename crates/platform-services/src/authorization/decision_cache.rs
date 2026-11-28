//! Decision cache for high-throughput authorization queries.

use super::permission::Permission;
use std::collections::HashMap;
use std::sync::RwLock;

/// In-memory cache for evaluated authorization decisions.
#[derive(Default)]
pub struct DecisionCache {
    cache: RwLock<HashMap<(String, Permission), bool>>,
}

impl DecisionCache {
    pub fn new() -> Self {
        Self {
            cache: RwLock::new(HashMap::new()),
        }
    }

    pub fn get(&self, subject: &str, perm: &Permission) -> Option<bool> {
        let read = self.cache.read().unwrap();
        read.get(&(subject.to_string(), perm.clone())).copied()
    }

    pub fn insert(&self, subject: &str, perm: Permission, allowed: bool) {
        let mut write = self.cache.write().unwrap();
        write.insert((subject.to_string(), perm), allowed);
    }

    pub fn invalidate(&self) {
        let mut write = self.cache.write().unwrap();
        write.clear();
    }
}
