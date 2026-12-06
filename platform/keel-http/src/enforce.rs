//! The kernel enforcement point (K06): every routed operation passes
//! identity -> tenant -> capability -> policy -> admission before a handler
//! runs. Fail-closed: an absent decision is a denial.

use platform_services::authorization::{Permission, PolicyEvaluator};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnforcementOutcome {
    Allowed,
    Denied,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnforcementError {
    Unauthenticated,
    Denied,
    TenantBudgetExhausted,
}

pub fn decide(
    evaluator: &PolicyEvaluator,
    assigned_roles: &[String],
    required: &Permission,
) -> EnforcementOutcome {
    match evaluator.check_permission(assigned_roles, required) {
        Ok(()) => EnforcementOutcome::Allowed,
        Err(_) => EnforcementOutcome::Denied,
    }
}

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Per-tenant in-flight reservation. A reservation is released when the guard is
/// dropped, so every execution path (success, error, timeout, panic-unwind) gives
/// the slot back. `ponytail:` global mutex over the counts -- fine for admission
/// bookkeeping; shard per-tenant if contention ever shows in a profile.
#[derive(Clone)]
pub struct TenantBudget {
    max: usize,
    counts: Arc<Mutex<HashMap<String, usize>>>,
}

/// Holds one reserved slot until dropped.
pub struct Reservation {
    tenant: String,
    counts: Arc<Mutex<HashMap<String, usize>>>,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if let Ok(mut counts) = self.counts.lock() {
            if let Some(n) = counts.get_mut(&self.tenant) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    counts.remove(&self.tenant);
                }
            }
        }
    }
}

impl TenantBudget {
    pub fn new(max: usize) -> Self {
        Self { max, counts: Arc::new(Mutex::new(HashMap::new())) }
    }

    /// Reserve a slot or return `None` when the tenant is at its limit.
    pub fn try_reserve(&self, tenant: &str) -> Option<Reservation> {
        let mut counts = self.counts.lock().ok()?;
        let entry = counts.entry(tenant.to_string()).or_insert(0);
        if *entry >= self.max {
            return None;
        }
        *entry += 1;
        Some(Reservation { tenant: tenant.to_string(), counts: self.counts.clone() })
    }
}
