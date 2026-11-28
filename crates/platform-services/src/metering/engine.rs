//! Metering engine for resource tracking and fail-closed budget enforcement (P10.15).

use crate::metering::budget::{BudgetStatus, TenantBudget};
use crate::metering::error::MeteringError;
use crate::metering::resource::{MeteredResource, MeteringRecord};
use kernel::identity::TenantId;
use std::collections::HashMap;
use std::time::SystemTime;

/// In-memory metering engine tracking tenant resource consumption and enforce budgets.
#[derive(Default)]
pub struct MeteringEngine {
    records: Vec<MeteringRecord>,
    budgets: HashMap<TenantId, TenantBudget>,
}

impl MeteringEngine {
    pub fn new() -> Self {
        Self {
            records: Vec::new(),
            budgets: HashMap::new(),
        }
    }

    /// Sets or updates the budget definition for a tenant.
    pub fn set_tenant_budget(&mut self, budget: TenantBudget) {
        self.budgets.insert(budget.tenant_id, budget);
    }

    /// Records resource consumption and validates budget headroom.
    pub fn record_usage(
        &mut self,
        tenant_id: TenantId,
        resource: MeteredResource,
        now: SystemTime,
    ) -> Result<BudgetStatus, MeteringError> {
        let record = MeteringRecord::new(tenant_id, resource, now);
        self.records.push(record);

        self.assert_budget_headroom(&tenant_id)
    }

    /// Calculates total spend in micro-dollars for a tenant across all records.
    pub fn calculate_tenant_spend_micros(&self, tenant_id: &TenantId) -> u64 {
        self.records
            .iter()
            .filter(|r| &r.tenant_id == tenant_id)
            .map(|r| r.cost_micros)
            .sum()
    }

    /// Asserts that the tenant has not breached their hard budget cap.
    pub fn assert_budget_headroom(
        &self,
        tenant_id: &TenantId,
    ) -> Result<BudgetStatus, MeteringError> {
        let usage_micros = self.calculate_tenant_spend_micros(tenant_id);

        if let Some(budget) = self.budgets.get(tenant_id) {
            let status = budget.evaluate(usage_micros);
            if let BudgetStatus::HardCapExceeded { cap_micros, .. } = status {
                return Err(MeteringError::HardBudgetCapExceeded {
                    tenant_id: tenant_id.to_string(),
                    usage_micros,
                    cap_micros,
                });
            }
            Ok(status)
        } else {
            // Unbounded budget
            Ok(BudgetStatus::WithinBudget {
                usage_micros,
                budget_micros: u64::MAX,
                percentage: 0.0,
            })
        }
    }
}
