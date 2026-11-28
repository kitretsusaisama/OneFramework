//! Secret reference resolution without plaintext exposure in configuration (P14.9).

use std::collections::HashMap;
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SecretResolverError {
    #[error("Secret reference '{0}' not found in registry")]
    SecretNotFound(String),
}

/// A reference to a secret stored in an external vault, environment, or secure store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "key")]
pub enum SecretRef {
    Env(String),
    Vault(String),
    Static(String),
}

impl SecretRef {
    pub fn env(key: impl Into<String>) -> Self {
        Self::Env(key.into())
    }

    pub fn vault(key: impl Into<String>) -> Self {
        Self::Vault(key.into())
    }

    pub fn static_val(val: impl Into<String>) -> Self {
        Self::Static(val.into())
    }
}

/// Abstract contract for securely resolving credentials.
pub trait SecretResolver: Send + Sync {
    fn resolve(&self, secret_ref: &SecretRef) -> Result<String, SecretResolverError>;
}

/// Thread-safe in-memory secret resolver for test and production adapter setups.
#[derive(Debug, Default)]
pub struct InMemorySecretResolver {
    vault_entries: RwLock<HashMap<String, String>>,
    env_entries: RwLock<HashMap<String, String>>,
}

impl InMemorySecretResolver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_vault_secret(&self, key: impl Into<String>, secret: impl Into<String>) {
        let mut map = self.vault_entries.write().unwrap();
        map.insert(key.into(), secret.into());
    }

    pub fn register_env_secret(&self, key: impl Into<String>, secret: impl Into<String>) {
        let mut map = self.env_entries.write().unwrap();
        map.insert(key.into(), secret.into());
    }
}

impl SecretResolver for InMemorySecretResolver {
    fn resolve(&self, secret_ref: &SecretRef) -> Result<String, SecretResolverError> {
        match secret_ref {
            SecretRef::Static(val) => Ok(val.clone()),
            SecretRef::Vault(key) => {
                let map = self.vault_entries.read().unwrap();
                map.get(key)
                    .cloned()
                    .ok_or_else(|| SecretResolverError::SecretNotFound(key.clone()))
            }
            SecretRef::Env(key) => {
                let map = self.env_entries.read().unwrap();
                map.get(key)
                    .cloned()
                    .ok_or_else(|| SecretResolverError::SecretNotFound(key.clone()))
            }
        }
    }
}
