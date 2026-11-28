//! WebAssembly execution resource limits.

use serde::{Deserialize, Serialize};

/// Resource constraints imposed on WebAssembly guest executions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WasmResourceLimits {
    pub max_memory_bytes: usize,
    pub max_table_elements: u32,
    pub max_instances: usize,
    pub max_tables: usize,
    pub max_memories: usize,
    pub max_fuel: u64,
    pub max_execution_ms: u64,
}

impl Default for WasmResourceLimits {
    fn default() -> Self {
        Self {
            max_memory_bytes: 64 * 1024 * 1024, // 64 MB default
            max_table_elements: 10_000,
            max_instances: 100,
            max_tables: 1,
            max_memories: 1,
            max_fuel: 1_000_000,
            max_execution_ms: 5000,
        }
    }
}
