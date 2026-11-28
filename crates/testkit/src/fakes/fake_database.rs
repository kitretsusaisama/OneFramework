use std::collections::HashMap;
use std::sync::RwLock;

#[derive(Debug, Default)]
pub struct FakeDatabase {
    tables: RwLock<HashMap<String, HashMap<String, Vec<u8>>>>,
}

impl FakeDatabase {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, table: &str, id: &str, data: Vec<u8>) {
        let mut tables = self.tables.write().unwrap();
        tables
            .entry(table.to_string())
            .or_default()
            .insert(id.to_string(), data);
    }

    pub fn get(&self, table: &str, id: &str) -> Option<Vec<u8>> {
        let tables = self.tables.read().unwrap();
        tables.get(table)?.get(id).cloned()
    }

    pub fn count(&self, table: &str) -> usize {
        let tables = self.tables.read().unwrap();
        tables.get(table).map(|t| t.len()).unwrap_or(0)
    }
}
