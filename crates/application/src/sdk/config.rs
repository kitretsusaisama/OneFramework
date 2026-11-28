//! Configuration and options for the external developer SDK (P10.13).

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Configuration options for the Kelson client SDK.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SdkConfig {
    pub base_url: String,
    pub api_key: Option<String>,
    pub timeout_ms: u64,
    pub max_retries: u32,
    pub initial_backoff_ms: u64,
}

impl Default for SdkConfig {
    fn default() -> Self {
        Self {
            base_url: "https://api.kelson.enterprise".to_string(),
            api_key: None,
            timeout_ms: 10_000,
            max_retries: 3,
            initial_backoff_ms: 200,
        }
    }
}

impl SdkConfig {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            ..Default::default()
        }
    }

    pub fn with_api_key(mut self, api_key: impl Into<String>) -> Self {
        self.api_key = Some(api_key.into());
        self
    }

    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
    }
}
