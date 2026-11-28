use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct PublicKey {
    pub key_id: String,
    pub algorithm: String,
    pub key_bytes: Vec<u8>,
}

pub trait KeyProvider: Send + Sync {
    fn get_public_key(&self, key_id: &str) -> Option<PublicKey>;
}

#[derive(Debug, Default)]
pub struct InMemoryKeyProvider {
    keys: HashMap<String, PublicKey>,
}

impl InMemoryKeyProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, key: PublicKey) {
        self.keys.insert(key.key_id.clone(), key);
    }
}

impl KeyProvider for InMemoryKeyProvider {
    fn get_public_key(&self, key_id: &str) -> Option<PublicKey> {
        self.keys.get(key_id).cloned()
    }
}
