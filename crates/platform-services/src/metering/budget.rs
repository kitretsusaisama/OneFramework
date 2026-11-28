//! Multi-tier tenant budget definitions and governance states (P10.15).

use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};

/// Dynamic status of a tenant's resource consumption against assigned budget tiers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BudgetStatus {
    WithinBudget {
        usage_micros: u64,
        budget_micros: u64,
        percentage: f64,
    },
    Warning {
        usage_micros: u64,
        budget_micros: u64,
        percentage: f64,
    },
    Exhausted {
        usage_micros: u64,
        budget_micros: u64,
        percentage: f64,
    },
    HardCapExceeded {
        usage_micros: u64,
        cap_micros: u64,
        percentage: f64,
    },
}

/// Assigned budget thresholds for a specific tenant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TenantBudget {
    pub tenant_id: TenantId,
    pub monthly_budget_micros: u64,
    pub hard_cap_micros: u64,
}

impl TenantBudget {
    pub fn new(tenant_id: TenantId, monthly_budget_micros: u64, hard_cap_micros: u64) -> Self {
        Self {
            tenant_id,
            monthly_budget_micros,
            hard_cap_micros,
        }
    }

    /// Evaluates current spend against budget tiers.
    pub fn evaluate(&self, usage_micros: u64) -> BudgetStatus {
        if usage_micros >= self.hard_cap_micros {
            let percentage = (usage_micros as f64 / self.hard_cap_micros as f64) * 100.0;
            BudgetStatus::HardCapExceeded {
                usage_micros,
                cap_micros: self.hard_cap_micros,
                percentage,
            }
        } else if usage_micros >= self.monthly_budget_micros {
            let percentage = (usage_micros as f64 / self.monthly_budget_micros as f64) * 100.0;
            BudgetStatus::Exhausted {
                usage_micros,
                budget_micros: self.monthly_budget_micros,
                percentage,
            }
        } else if usage_micros as f64 >= self.monthly_budget_micros as f64 * 0.80 {
            let percentage = (usage_micros as f64 / self.monthly_budget_micros as f64) * 100.0;
            BudgetStatus::Warning {
                usage_micros,
                budget_micros: self.monthly_budget_micros,
                percentage,
            }
        } else {
            let percentage = if self.monthly_budget_micros > 0 {
                (usage_micros as f64 / self.monthly_budget_micros as f64) * 100.0
            } else {
                0.0
            };
            BudgetStatus::WithinBudget {
                usage_micros,
                budget_micros: self.monthly_budget_micros,
                percentage,
            }
        }
    }
}
