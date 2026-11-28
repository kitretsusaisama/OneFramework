//! Platform economics, resource metering, and budget governance (P10.15).

pub mod ai_economics;
pub mod budget;
pub mod engine;
pub mod error;
pub mod infra_cost;
pub mod resource;

pub use ai_economics::{AiEconomicsEngine, AiMeteringError, TokenBudget};
pub use budget::{BudgetStatus, TenantBudget};
pub use engine::MeteringEngine;
pub use error::MeteringError;
pub use infra_cost::{InfrastructureCostEngine, InfrastructureCostRecord};
pub use resource::{MeteredResource, MeteringRecord};
