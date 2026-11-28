//! Query Resource Governance, Memory Budgets, and Spill Limits (P17.6).

use kernel::data::DataError;
use serde::{Deserialize, Serialize};

/// Resource constraints governing query execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryResourceBudget {
    /// Maximum allowed memory usage in bytes before spilling or aborting.
    pub max_memory_bytes: u64,
    /// Maximum disk spill allowed in bytes before aborting the query.
    pub max_spill_bytes: u64,
    /// Maximum CPU execution time in milliseconds.
    pub max_cpu_ms: u64,
}

impl Default for QueryResourceBudget {
    fn default() -> Self {
        Self {
            max_memory_bytes: 64 * 1024 * 1024, // 64 MB
            max_spill_bytes: 256 * 1024 * 1024, // 256 MB
            max_cpu_ms: 10000,                  // 10s
        }
    }
}

/// Tracks memory and spill usage during query execution, enforcing fail-closed limits.
pub struct QueryResourceTracker {
    budget: QueryResourceBudget,
    allocated_memory: u64,
    spilled_bytes: u64,
    is_cancelled: bool,
}

impl QueryResourceTracker {
    pub fn new(budget: QueryResourceBudget) -> Self {
        Self {
            budget,
            allocated_memory: 0,
            spilled_bytes: 0,
            is_cancelled: false,
        }
    }

    pub fn cancel(&mut self) {
        self.is_cancelled = true;
    }

    pub fn check_cancelled(&self) -> Result<(), DataError> {
        if self.is_cancelled {
            return Err(DataError::ExecutionError(
                "Query was cancelled by operator or timeout".to_string(),
            ));
        }
        Ok(())
    }

    /// Allocate memory for intermediate join buffers or aggregation.
    /// If memory budget is exceeded, attempts to spill to disk.
    /// If spill quota is also exceeded, fails closed.
    pub fn allocate(&mut self, bytes: u64) -> Result<(), DataError> {
        self.check_cancelled()?;

        if self.allocated_memory + bytes <= self.budget.max_memory_bytes {
            self.allocated_memory += bytes;
            Ok(())
        } else {
            // Need to spill to disk
            let excess = (self.allocated_memory + bytes) - self.budget.max_memory_bytes;
            if self.spilled_bytes + excess <= self.budget.max_spill_bytes {
                self.spilled_bytes += excess;
                self.allocated_memory = self.budget.max_memory_bytes;
                Ok(())
            } else {
                Err(DataError::ResourceLimitExceeded {
                    resource: "query_memory_and_spill".to_string(),
                    limit: self.budget.max_memory_bytes + self.budget.max_spill_bytes,
                    requested: self.allocated_memory + self.spilled_bytes + bytes,
                })
            }
        }
    }

    pub fn allocated_memory(&self) -> u64 {
        self.allocated_memory
    }

    pub fn spilled_bytes(&self) -> u64 {
        self.spilled_bytes
    }
}
