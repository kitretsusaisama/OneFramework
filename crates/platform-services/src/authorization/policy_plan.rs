//! Bytecode-compiled DAG policy evaluation engine (KDEF / D1 Tier).
//!
//! Provides deterministic, bounded-cost authorization evaluation with fuel limits,
//! eliminating runtime source parsing or unbounded execution.

use kernel::error::AppError;
use serde::{Deserialize, Serialize};

/// Discrete evaluation decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PolicyDecision {
    Allow,
    Deny,
    DefaultDeny,
}

/// Bytecode instruction set for the policy DAG evaluator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PolicyOpCode {
    PushAttribute(String),
    PushConstant(String),
    Equal,
    NotEqual,
    Contains,
    And,
    Or,
    DenyIfFalse,
    TerminateAllow,
}

/// Evaluator execution fault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyFault {
    FuelExhausted,
    StackUnderflow,
    AttributeNotFound(String),
    StalenessExceeded,
}

impl From<PolicyFault> for AppError {
    fn from(fault: PolicyFault) -> Self {
        match fault {
            PolicyFault::FuelExhausted => {
                AppError::internal("KDEF_ERR_POLICY_FUEL_EXHAUSTED: evaluation exceeded limit")
            }
            PolicyFault::StackUnderflow => {
                AppError::internal("KDEF_ERR_POLICY_STACK_UNDERFLOW: malformed policy DAG")
            }
            PolicyFault::AttributeNotFound(attr) => {
                AppError::forbidden(format!("KDEF_ERR_POLICY_MISSING_ATTR: {attr}"))
            }
            PolicyFault::StalenessExceeded => {
                AppError::forbidden("ERR_POLICY_STALENESS_EXCEEDED: policy is stale")
            }
        }
    }
}

/// Pre-compiled policy evaluation plan (DAG/bytecode).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolicyEvaluationPlan {
    pub policy_id: String,
    pub instructions: Vec<PolicyOpCode>,
    pub max_fuel: u32,
    pub activated_at: Option<time::OffsetDateTime>,
    pub max_staleness_secs: Option<f64>,
}

impl Default for PolicyEvaluationPlan {
    fn default() -> Self {
        Self {
            policy_id: String::new(),
            instructions: Vec::new(),
            max_fuel: 1000,
            activated_at: None,
            max_staleness_secs: None,
        }
    }
}

impl PolicyEvaluationPlan {
    pub fn new(policy_id: impl Into<String>, max_fuel: u32) -> Self {
        Self {
            policy_id: policy_id.into(),
            instructions: Vec::new(),
            max_fuel,
            activated_at: None,
            max_staleness_secs: None,
        }
    }

    pub fn with_staleness_limit(
        mut self,
        activated_at: time::OffsetDateTime,
        max_staleness_secs: f64,
    ) -> Self {
        self.activated_at = Some(activated_at);
        self.max_staleness_secs = Some(max_staleness_secs);
        self
    }

    pub fn check_staleness_at(&self, now: time::OffsetDateTime) -> Result<(), PolicyFault> {
        if let (Some(act), Some(limit)) = (self.activated_at, self.max_staleness_secs) {
            let elapsed = (now - act).as_seconds_f64();
            if elapsed > limit {
                return Err(PolicyFault::StalenessExceeded);
            }
        }
        Ok(())
    }

    pub fn emit(mut self, op: PolicyOpCode) -> Self {
        self.instructions.push(op);
        self
    }

    /// Evaluates the policy bytecode against an attribute map within the fuel budget.
    pub fn evaluate<F>(&self, mut resolve_attr: F) -> Result<PolicyDecision, PolicyFault>
    where
        F: FnMut(&str) -> Option<String>,
    {
        if let (Some(act), Some(limit)) = (self.activated_at, self.max_staleness_secs) {
            let elapsed = (time::OffsetDateTime::now_utc() - act).as_seconds_f64();
            if elapsed > limit {
                return Err(PolicyFault::StalenessExceeded);
            }
        }
        let mut stack: Vec<String> = Vec::with_capacity(16);
        let mut bool_stack: Vec<bool> = Vec::with_capacity(16);
        let mut fuel = self.max_fuel;

        for op in &self.instructions {
            if fuel == 0 {
                return Err(PolicyFault::FuelExhausted);
            }
            fuel -= 1;

            match op {
                PolicyOpCode::PushAttribute(name) => {
                    let val = resolve_attr(name)
                        .ok_or_else(|| PolicyFault::AttributeNotFound(name.clone()))?;
                    stack.push(val);
                }
                PolicyOpCode::PushConstant(val) => {
                    stack.push(val.clone());
                }
                PolicyOpCode::Equal => {
                    let b = stack.pop().ok_or(PolicyFault::StackUnderflow)?;
                    let a = stack.pop().ok_or(PolicyFault::StackUnderflow)?;
                    bool_stack.push(a == b);
                }
                PolicyOpCode::NotEqual => {
                    let b = stack.pop().ok_or(PolicyFault::StackUnderflow)?;
                    let a = stack.pop().ok_or(PolicyFault::StackUnderflow)?;
                    bool_stack.push(a != b);
                }
                PolicyOpCode::Contains => {
                    let needle = stack.pop().ok_or(PolicyFault::StackUnderflow)?;
                    let haystack = stack.pop().ok_or(PolicyFault::StackUnderflow)?;
                    bool_stack.push(haystack.contains(&needle));
                }
                PolicyOpCode::And => {
                    let b = bool_stack.pop().ok_or(PolicyFault::StackUnderflow)?;
                    let a = bool_stack.pop().ok_or(PolicyFault::StackUnderflow)?;
                    bool_stack.push(a && b);
                }
                PolicyOpCode::Or => {
                    let b = bool_stack.pop().ok_or(PolicyFault::StackUnderflow)?;
                    let a = bool_stack.pop().ok_or(PolicyFault::StackUnderflow)?;
                    bool_stack.push(a || b);
                }
                PolicyOpCode::DenyIfFalse => {
                    let condition = bool_stack.pop().ok_or(PolicyFault::StackUnderflow)?;
                    if !condition {
                        return Ok(PolicyDecision::Deny);
                    }
                }
                PolicyOpCode::TerminateAllow => {
                    return Ok(PolicyDecision::Allow);
                }
            }
        }

        // If stack ended with a boolean value and wasn't explicitly terminated
        if let Some(true) = bool_stack.pop() {
            Ok(PolicyDecision::Allow)
        } else {
            Ok(PolicyDecision::DefaultDeny)
        }
    }
}
