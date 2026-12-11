//! In-memory cache implementation for eghil-host-demo.

use eghil_caching::CachePort;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

#[derive(Clone)]
struct CacheEntry {
    value: Vec<u8>,
    expires_at: Option<Instant>,
}

impl CacheEntry {
    fn is_expired(&self) -> bool {
        self.expires_at
            .map(|t| Instant::now() >= t)
            .unwrap_or(false)
    }
}

pub struct MemoryCache {
    inner: RwLock<HashMap<String, CacheEntry>>,
    atomic: Mutex<()>,
    max_entries: usize,
}

impl MemoryCache {
    pub fn new(max_entries: u64) -> Self {
        Self {
            inner: RwLock::new(HashMap::new()),
            atomic: Mutex::new(()),
            max_entries: max_entries as usize,
        }
    }

    pub fn shared(max_entries: u64) -> Arc<Self> {
        Arc::new(Self::new(max_entries))
    }
}

impl CachePort for MemoryCache {
    fn get(&self, key: &str) -> Option<Vec<u8>> {
        let read = self.inner.read().ok()?;
        let entry = read.get(key)?;
        if entry.is_expired() {
            drop(read);
            if let Ok(mut write) = self.inner.write() {
                write.remove(key);
            }
            return None;
        }
        Some(entry.value.clone())
    }

    fn put(&self, key: &str, value: Vec<u8>, ttl_secs: Option<u64>) {
        if let Ok(mut write) = self.inner.write() {
            if write.len() >= self.max_entries && !write.contains_key(key) {
                write.retain(|_, v| !v.is_expired());
                if write.len() >= self.max_entries {
                    if let Some(first_key) = write.keys().next().cloned() {
                        write.remove(&first_key);
                    }
                }
            }
            let entry = CacheEntry {
                value,
                expires_at: ttl_secs.map(|s| Instant::now() + Duration::from_secs(s)),
            };
            write.insert(key.to_string(), entry);
        }
    }

    fn delete(&self, key: &str) {
        if let Ok(mut write) = self.inner.write() {
            write.remove(key);
        }
    }

    fn put_if_absent(&self, key: &str, value: Vec<u8>, ttl_secs: Option<u64>) -> bool {
        let _guard = self.atomic.lock().unwrap();
        if self.get(key).is_some() {
            return false;
        }
        self.put(key, value, ttl_secs);
        true
    }

    fn delete_if_equals(&self, key: &str, expected: &[u8]) -> bool {
        let _guard = self.atomic.lock().unwrap();
        match self.get(key) {
            Some(current) if current == expected => {
                self.delete(key);
                true
            }
            _ => false,
        }
    }

    fn invalidate_prefix(&self, prefix: &str) {
        if let Ok(mut write) = self.inner.write() {
            write.retain(|k, _| !k.starts_with(prefix));
        }
    }
}
