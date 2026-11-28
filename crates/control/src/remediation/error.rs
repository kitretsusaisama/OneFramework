//! Errors for automated remediation and operational incident control (P10.12).

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq, Clone)]
pub enum RemediationError {
    #[error("Remediation aborted due to stale operational signal {signal_id}: age is {age_seconds}s (max allowed is {max_allowed}s)")]
    StaleSignalAborted {
        signal_id: String,
        age_seconds: u64,
        max_allowed: u32,
    },

    #[error("Remediation cooldown active: must wait {remaining_seconds}s before executing next action")]
    CooldownActive { remaining_seconds: u64 },

    #[error("Remediation rate limit exceeded: attempted {action_count} actions in window (max allowed is {max_allowed})")]
    RateLimitExceeded {
        action_count: u32,
        max_allowed: u32,
    },

    #[error("Dual-control approval required for high-risk remediation action: {action}")]
    DualControlRequired { action: String },

    #[error("Remediation action failed: {reason}")]
    ActionExecutionFailed { reason: String },
}
