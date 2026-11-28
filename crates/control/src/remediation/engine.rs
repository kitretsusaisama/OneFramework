//! Safety-bounded automated remediation engine and incident governance (P10.12).

use crate::deployment::DeploymentId;
use crate::remediation::error::RemediationError;
use kernel::identity::{RegionId, TenantId};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::time::{Duration, SystemTime};
use uuid::Uuid;

/// Categorical actions supported by the remediation engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemediationAction {
    RestartNode { node_id: String },
    EvictLease { lease_key: String },
    ThrottleTenantTraffic { tenant_id: TenantId, max_rps: u32 },
    IsolatePartition { region_id: RegionId },
    RollbackDeployment { deployment_id: DeploymentId },
}

impl RemediationAction {
    /// Identifies whether the action is destructive and requires human dual-control.
    pub fn is_destructive(&self) -> bool {
        matches!(
            self,
            Self::IsolatePartition { .. } | Self::RollbackDeployment { .. }
        )
    }

    pub fn action_name(&self) -> &'static str {
        match self {
            Self::RestartNode { .. } => "RestartNode",
            Self::EvictLease { .. } => "EvictLease",
            Self::ThrottleTenantTraffic { .. } => "ThrottleTenantTraffic",
            Self::IsolatePartition { .. } => "IsolatePartition",
            Self::RollbackDeployment { .. } => "RollbackDeployment",
        }
    }
}

/// Bounded safety parameters preventing incident amplification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemediationSafetyPolicy {
    pub max_actions_per_hour: u32,
    pub cooldown_seconds: u32,
    pub max_signal_age_seconds: u32,
    pub require_dual_control_for_destructive: bool,
}

impl Default for RemediationSafetyPolicy {
    fn default() -> Self {
        Self {
            max_actions_per_hour: 5,
            cooldown_seconds: 60,
            max_signal_age_seconds: 30,
            require_dual_control_for_destructive: true,
        }
    }
}

/// Operational telemetry or SLO breach signal triggering remediation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemediationSignal {
    pub signal_id: Uuid,
    pub signal_type: String,
    pub timestamp: SystemTime,
    pub severity: u8,
    pub description: String,
}

/// Audit record of an executed remediation action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemediationRecord {
    pub execution_id: Uuid,
    pub signal_id: Uuid,
    pub action: RemediationAction,
    pub executed_at: SystemTime,
    pub approved_by_dual_control: bool,
}

/// Automated remediation engine with strict safety bounds.
pub struct RemediationEngine {
    policy: RemediationSafetyPolicy,
    execution_history: VecDeque<RemediationRecord>,
    last_executed_at: Option<SystemTime>,
}

impl RemediationEngine {
    pub fn new(policy: RemediationSafetyPolicy) -> Self {
        Self {
            policy,
            execution_history: VecDeque::new(),
            last_executed_at: None,
        }
    }

    /// Evaluates signal freshness, cooldown, rate limits, and dual-control approval before executing.
    pub fn execute_remediation(
        &mut self,
        signal: &RemediationSignal,
        action: RemediationAction,
        approval_token: Option<&str>,
        now: SystemTime,
    ) -> Result<RemediationRecord, RemediationError> {
        // 1. Freshness check: Reject stale signals to prevent flapping / outdated reactions
        let signal_age = now
            .duration_since(signal.timestamp)
            .unwrap_or(Duration::ZERO)
            .as_secs();

        if signal_age > self.policy.max_signal_age_seconds as u64 {
            return Err(RemediationError::StaleSignalAborted {
                signal_id: signal.signal_id.to_string(),
                age_seconds: signal_age,
                max_allowed: self.policy.max_signal_age_seconds,
            });
        }

        // 2. Cooldown check
        if let Some(last_exec) = self.last_executed_at {
            let elapsed = now
                .duration_since(last_exec)
                .unwrap_or(Duration::ZERO)
                .as_secs();

            if elapsed < self.policy.cooldown_seconds as u64 {
                let remaining = (self.policy.cooldown_seconds as u64) - elapsed;
                return Err(RemediationError::CooldownActive {
                    remaining_seconds: remaining,
                });
            }
        }

        // 3. Hourly rate limit check
        let one_hour_ago = now.checked_sub(Duration::from_secs(3600)).unwrap_or(now);

        let actions_in_window = self
            .execution_history
            .iter()
            .filter(|r| r.executed_at >= one_hour_ago)
            .count() as u32;

        if actions_in_window >= self.policy.max_actions_per_hour {
            return Err(RemediationError::RateLimitExceeded {
                action_count: actions_in_window,
                max_allowed: self.policy.max_actions_per_hour,
            });
        }

        // 4. Dual-control enforcement for destructive operations
        let approved_by_dual_control =
            if action.is_destructive() && self.policy.require_dual_control_for_destructive {
                match approval_token {
                    Some(token) if token.starts_with("dual_approved_") => true,
                    _ => {
                        return Err(RemediationError::DualControlRequired {
                            action: action.action_name().to_string(),
                        });
                    }
                }
            } else {
                false
            };

        // 5. Commit record
        let record = RemediationRecord {
            execution_id: Uuid::now_v7(),
            signal_id: signal.signal_id,
            action,
            executed_at: now,
            approved_by_dual_control,
        };

        self.last_executed_at = Some(now);
        self.execution_history.push_back(record.clone());

        Ok(record)
    }

    pub fn execution_count(&self) -> usize {
        self.execution_history.len()
    }
}
