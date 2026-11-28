use std::collections::HashMap;
use std::sync::RwLock;

#[derive(Debug, Default)]
pub struct FakeStorage {
    objects: RwLock<HashMap<String, Vec<u8>>>,
}

impl FakeStorage {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn put(&self, key: &str, bytes: Vec<u8>) {
        let mut obs = self.objects.write().unwrap();
        obs.insert(key.to_string(), bytes);
    }

    pub fn get(&self, key: &str) -> Option<Vec<u8>> {
        let obs = self.objects.read().unwrap();
        obs.get(key).cloned()
    }

    pub fn exists(&self, key: &str) -> bool {
        let obs = self.objects.read().unwrap();
        obs.contains_key(key)
    }
}
