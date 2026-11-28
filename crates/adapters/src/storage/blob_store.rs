use std::collections::HashMap;
use std::sync::RwLock;

pub trait BlobStore: Send + Sync {
    fn put(
        &self,
        key: &str,
        data: Vec<u8>,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send;
    fn get(
        &self,
        key: &str,
    ) -> impl std::future::Future<Output = Result<Option<Vec<u8>>, String>> + Send;
    fn delete(&self, key: &str) -> impl std::future::Future<Output = Result<bool, String>> + Send;
}

#[derive(Debug, Default)]
pub struct InMemoryBlobStore {
    store: RwLock<HashMap<String, Vec<u8>>>,
}

impl InMemoryBlobStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl BlobStore for InMemoryBlobStore {
    async fn put(&self, key: &str, data: Vec<u8>) -> Result<(), String> {
        let mut map = self.store.write().map_err(|e| e.to_string())?;
        map.insert(key.to_string(), data);
        Ok(())
    }

    async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        let map = self.store.read().map_err(|e| e.to_string())?;
        Ok(map.get(key).cloned())
    }

    async fn delete(&self, key: &str) -> Result<bool, String> {
        let mut map = self.store.write().map_err(|e| e.to_string())?;
        Ok(map.remove(key).is_some())
    }
}
