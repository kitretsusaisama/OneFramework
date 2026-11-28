use std::collections::HashMap;
use std::sync::RwLock;

pub trait MetadataStore: Send + Sync {
    fn set_metadata(
        &self,
        key: &str,
        metadata: HashMap<String, String>,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send;
    fn get_metadata(
        &self,
        key: &str,
    ) -> impl std::future::Future<Output = Result<Option<HashMap<String, String>>, String>> + Send;
}

#[derive(Debug, Default)]
pub struct InMemoryMetadataStore {
    store: RwLock<HashMap<String, HashMap<String, String>>>,
}

impl InMemoryMetadataStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl MetadataStore for InMemoryMetadataStore {
    async fn set_metadata(
        &self,
        key: &str,
        metadata: HashMap<String, String>,
    ) -> Result<(), String> {
        let mut map = self.store.write().map_err(|e| e.to_string())?;
        map.insert(key.to_string(), metadata);
        Ok(())
    }

    async fn get_metadata(&self, key: &str) -> Result<Option<HashMap<String, String>>, String> {
        let map = self.store.read().map_err(|e| e.to_string())?;
        Ok(map.get(key).cloned())
    }
}
