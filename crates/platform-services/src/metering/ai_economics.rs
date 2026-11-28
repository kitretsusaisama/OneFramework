//! AI Economics, Token Budgets, Atomic Reservations, and Cost Governance (P13.8).

use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::RwLock;

#[derive(Debug, Error, PartialEq, Eq, Clone)]
pub enum AiMeteringError {
    #[error("AI_BUDGET_EXHAUSTED: Tenant '{0}' has exhausted its allocated token budget ({1} + {2} > {3})")]
    BudgetExhausted(TenantId, u64, u64, u64),

    #[error("AI_BUDGET_NOT_FOUND: No token budget found for tenant '{0}'")]
    BudgetNotFound(TenantId),
}

/// Token budget tracking per tenant with atomic reservation support.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenBudget {
    pub tenant_id: TenantId,
    pub allocated_tokens: u64,
    pub reserved_tokens: u64,
    pub consumed_tokens: u64,
    pub hard_limit: bool,
}

impl TokenBudget {
    pub fn new(tenant_id: TenantId, allocated_tokens: u64, hard_limit: bool) -> Self {
        Self {
            tenant_id,
            allocated_tokens,
            reserved_tokens: 0,
            consumed_tokens: 0,
            hard_limit,
        }
    }

    pub fn available_tokens(&self) -> u64 {
        self.allocated_tokens
            .saturating_sub(self.consumed_tokens + self.reserved_tokens)
    }
}

/// Thread-safe AI economics and token metering engine.
#[derive(Clone, Default)]
pub struct AiEconomicsEngine {
    budgets: Arc<RwLock<HashMap<TenantId, TokenBudget>>>,
}

impl AiEconomicsEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets or updates a tenant's token budget.
    pub async fn set_budget(&self, budget: TokenBudget) {
        let mut lock = self.budgets.write().await;
        lock.insert(budget.tenant_id, budget);
    }

    /// Reserves tokens atomically prior to initiating a model completion.
    pub async fn reserve_tokens(
        &self,
        tenant_id: TenantId,
        estimated_tokens: u64,
    ) -> Result<(), AiMeteringError> {
        let mut lock = self.budgets.write().await;
        let budget = lock
            .get_mut(&tenant_id)
            .ok_or(AiMeteringError::BudgetNotFound(tenant_id))?;

        let total_projected = budget.consumed_tokens + budget.reserved_tokens + estimated_tokens;
        if budget.hard_limit && total_projected > budget.allocated_tokens {
            return Err(AiMeteringError::BudgetExhausted(
                tenant_id,
                budget.consumed_tokens + budget.reserved_tokens,
                estimated_tokens,
                budget.allocated_tokens,
            ));
        }

        budget.reserved_tokens += estimated_tokens;
        Ok(())
    }

    /// Settles actual token usage post-completion and releases the corresponding reservation.
    pub async fn settle_usage(
        &self,
        tenant_id: TenantId,
        reserved_tokens: u64,
        actual_tokens: u64,
    ) -> Result<(), AiMeteringError> {
        let mut lock = self.budgets.write().await;
        let budget = lock
            .get_mut(&tenant_id)
            .ok_or(AiMeteringError::BudgetNotFound(tenant_id))?;

        budget.reserved_tokens = budget.reserved_tokens.saturating_sub(reserved_tokens);
        budget.consumed_tokens += actual_tokens;
        Ok(())
    }

    /// Releases a reservation without consuming tokens (e.g. if the invocation was cancelled or failed).
    pub async fn release_reservation(
        &self,
        tenant_id: TenantId,
        reserved_tokens: u64,
    ) -> Result<(), AiMeteringError> {
        let mut lock = self.budgets.write().await;
        let budget = lock
            .get_mut(&tenant_id)
            .ok_or(AiMeteringError::BudgetNotFound(tenant_id))?;

        budget.reserved_tokens = budget.reserved_tokens.saturating_sub(reserved_tokens);
        Ok(())
    }

    /// Returns current budget state for a tenant.
    pub async fn get_budget(&self, tenant_id: TenantId) -> Option<TokenBudget> {
        let lock = self.budgets.read().await;
        lock.get(&tenant_id).cloned()
    }
}
