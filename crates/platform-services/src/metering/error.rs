//! Error types for platform resource metering and budget enforcement (P10.15).

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq, Clone)]
pub enum MeteringError {
    #[error("Tenant {tenant_id} exceeded hard budget cap: usage is {usage_micros} µ$, hard cap is {cap_micros} µ$")]
    HardBudgetCapExceeded {
        tenant_id: String,
        usage_micros: u64,
        cap_micros: u64,
    },

    #[error("Invalid budget definition: {0}")]
    InvalidBudgetDefinition(String),
}
