//! Versioned infrastructure operation semantics shared by adapter manifests.
//!
//! These types describe guarantees at the adapter boundary. A declaration is
//! a contract claim, not proof that a provider passed its conformance suite.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConsistencyGuarantee {
    Strong,
    ReadAfterWrite,
    Eventual,
    BestEffort,
    ProviderDefined,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OrderingGuarantee {
    None,
    PerKey,
    PerPartition,
    PerStream,
    Transactional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DurabilityGuarantee {
    Volatile,
    ProcessLocal,
    Persistent,
    ProviderAcknowledged,
    Conditional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IdempotencyGuarantee {
    None,
    NaturallyIdempotent,
    CallerKey,
    ProviderKey,
    ConsumerDeduplication,
    TransactionBound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CancellationGuarantee {
    Cooperative,
    BeforeCommit,
    BestEffort,
    UnknownAfterSubmit,
    NotApplicable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RetrySafety {
    Never,
    IdempotentOnly,
    IdempotencyKeyRequired,
    ReconcileAfterAmbiguous,
    Safe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FailureMode {
    Timeout,
    Throttled,
    PartialResponse,
    TlsFailure,
    CredentialExpired,
    ConnectionReset,
    Unavailable,
    Conflict,
    RateLimited,
    PermanentRejection,
    UnknownOutcome,
}

/// Semantics of one adapter operation (or the explicit `default` operation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationSemantics {
    /// Hard per-operation timeout ceiling. Callers may choose a smaller deadline.
    pub timeout_ms: u64,
    pub consistency: ConsistencyGuarantee,
    pub ordering: OrderingGuarantee,
    pub durability: DurabilityGuarantee,
    pub idempotency: IdempotencyGuarantee,
    pub cancellation: CancellationGuarantee,
    pub retry_safety: RetrySafety,
    #[serde(default)]
    pub failure_modes: Vec<FailureMode>,
}

impl OperationSemantics {
    pub fn validate(&self, operation: &str) -> Result<(), String> {
        if self.timeout_ms == 0 || self.timeout_ms > 300_000 {
            return Err(format!(
                "operation '{operation}' timeout_ms must be within 1..=300000"
            ));
        }
        if self.failure_modes.is_empty() {
            return Err(format!(
                "operation '{operation}' must declare at least one failure mode"
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        if self.failure_modes.iter().any(|mode| !seen.insert(*mode)) {
            return Err(format!(
                "operation '{operation}' declares a duplicate failure mode"
            ));
        }
        if self.retry_safety == RetrySafety::IdempotentOnly
            && self.idempotency == IdempotencyGuarantee::None
        {
            return Err(format!(
                "operation '{operation}' cannot use idempotent-only retries without an idempotency guarantee"
            ));
        }
        if self.retry_safety == RetrySafety::IdempotencyKeyRequired
            && !matches!(
                self.idempotency,
                IdempotencyGuarantee::CallerKey
                    | IdempotencyGuarantee::ProviderKey
                    | IdempotencyGuarantee::ConsumerDeduplication
                    | IdempotencyGuarantee::TransactionBound
            )
        {
            return Err(format!(
                "operation '{operation}' requires a retry key but declares no key-backed idempotency"
            ));
        }
        if self.retry_safety == RetrySafety::Safe && self.idempotency == IdempotencyGuarantee::None
        {
            return Err(format!(
                "operation '{operation}' cannot claim unconditional retry safety without an idempotency guarantee"
            ));
        }
        if self.retry_safety == RetrySafety::ReconcileAfterAmbiguous
            && (!self.failure_modes.contains(&FailureMode::UnknownOutcome)
                || !matches!(
                    self.idempotency,
                    IdempotencyGuarantee::CallerKey
                        | IdempotencyGuarantee::ProviderKey
                        | IdempotencyGuarantee::ConsumerDeduplication
                        | IdempotencyGuarantee::TransactionBound
                ))
        {
            return Err(format!(
                "operation '{operation}' must declare unknown-outcome and a deduplication guarantee before reconciliation retries"
            ));
        }
        if self.failure_modes.contains(&FailureMode::UnknownOutcome)
            && !matches!(
                self.retry_safety,
                RetrySafety::Never | RetrySafety::ReconcileAfterAmbiguous
            )
        {
            return Err(format!(
                "operation '{operation}' must reconcile or refuse retries after an unknown outcome"
            ));
        }
        if self.cancellation == CancellationGuarantee::UnknownAfterSubmit
            && self.retry_safety == RetrySafety::Safe
        {
            return Err(format!(
                "operation '{operation}' cannot be unconditionally retry-safe when cancellation outcome is unknown"
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResilienceSpec {
    /// Total attempts, including the original call. This is a ceiling, not a mandate.
    pub max_attempts: u32,
    pub initial_backoff_ms: u64,
    pub max_backoff_ms: u64,
    /// Shared retry budget for all operations using this adapter instance.
    pub retry_budget_per_minute: u32,
    /// Maximum cumulative time spent retrying one operation, not counting initial execution.
    pub total_retry_budget_ms: u64,
    pub breaker_failure_threshold: u32,
    pub breaker_cooldown_ms: u64,
    pub max_in_flight: u32,
}

impl ResilienceSpec {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=8).contains(&self.max_attempts) {
            return Err("resilience.max_attempts must be within 1..=8".into());
        }
        if self.initial_backoff_ms > self.max_backoff_ms || self.max_backoff_ms > 300_000 {
            return Err("resilience backoff must be ordered and capped at 300000ms".into());
        }
        if self.max_attempts > 1
            && (self.retry_budget_per_minute == 0 || self.total_retry_budget_ms == 0)
        {
            return Err(
                "retrying adapters require non-zero request and per-minute retry budgets".into(),
            );
        }
        if self.total_retry_budget_ms > 600_000
            || (self.max_attempts == 1 && self.total_retry_budget_ms != 0)
        {
            return Err("resilience total retry budget must be zero for single-attempt adapters and at most 600000ms otherwise".into());
        }
        if self.retry_budget_per_minute > 100_000 {
            return Err("resilience retry budget exceeds the global safety ceiling".into());
        }
        if self.breaker_failure_threshold == 0 || self.breaker_cooldown_ms == 0 {
            return Err("circuit breaker threshold and cooldown must be non-zero".into());
        }
        if self.max_in_flight == 0 || self.max_in_flight > 100_000 {
            return Err("resilience.max_in_flight must be within 1..=100000".into());
        }
        Ok(())
    }
}

/// Metadata only. Secret bytes are always obtained from a SecretProvider at runtime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CredentialRotationSpec {
    pub source: String,
    pub strategy: CredentialRotationStrategy,
    pub overlap_secs: u64,
    pub refresh_timeout_ms: u64,
    pub revocation_timeout_secs: u64,
    pub require_readiness_before_swap: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CredentialRotationStrategy {
    NotApplicable,
    HotSwap,
    Reconnect,
    RestartRequired,
}

impl CredentialRotationSpec {
    pub fn validate(&self) -> Result<(), String> {
        if self.source.trim().is_empty() {
            return Err("credentials.source must be non-empty".into());
        }
        match self.strategy {
            CredentialRotationStrategy::NotApplicable => {
                if self.source != "none"
                    || self.overlap_secs != 0
                    || self.refresh_timeout_ms != 0
                    || self.revocation_timeout_secs != 0
                    || self.require_readiness_before_swap
                {
                    return Err(
                        "not-applicable credential rotation must use source=none and zero rotation deadlines".into(),
                    );
                }
            }
            _ => {
                if self.source != "secret-provider" {
                    return Err("live credentials must be referenced through SecretProvider".into());
                }
                if self.refresh_timeout_ms == 0
                    || self.refresh_timeout_ms > 300_000
                    || self.revocation_timeout_secs == 0
                    || self.revocation_timeout_secs > 86_400
                {
                    return Err(
                        "credential refresh/revocation deadlines must be non-zero and bounded"
                            .into(),
                    );
                }
                if !self.require_readiness_before_swap {
                    return Err(
                        "live credential rotation must validate readiness before activation".into(),
                    );
                }
                if self.overlap_secs > 86_400 {
                    return Err("credential overlap may not exceed 24 hours".into());
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(
        retry_safety: RetrySafety,
        idempotency: IdempotencyGuarantee,
        failures: Vec<FailureMode>,
    ) -> OperationSemantics {
        OperationSemantics {
            timeout_ms: 1000,
            consistency: ConsistencyGuarantee::Strong,
            ordering: OrderingGuarantee::PerKey,
            durability: DurabilityGuarantee::Persistent,
            idempotency,
            cancellation: CancellationGuarantee::Cooperative,
            retry_safety,
            failure_modes: failures,
        }
    }

    #[test]
    fn retry_contract_rejects_safe_unknown_and_unkeyed_reconciliation_claims() {
        assert!(op(
            RetrySafety::Safe,
            IdempotencyGuarantee::None,
            vec![FailureMode::Timeout]
        )
        .validate("read")
        .is_err());
        assert!(op(
            RetrySafety::ReconcileAfterAmbiguous,
            IdempotencyGuarantee::NaturallyIdempotent,
            vec![FailureMode::UnknownOutcome]
        )
        .validate("publish")
        .is_err());
        assert!(op(
            RetrySafety::Safe,
            IdempotencyGuarantee::NaturallyIdempotent,
            vec![FailureMode::Timeout]
        )
        .validate("read")
        .is_ok());
        assert!(op(
            RetrySafety::ReconcileAfterAmbiguous,
            IdempotencyGuarantee::ConsumerDeduplication,
            vec![FailureMode::UnknownOutcome]
        )
        .validate("publish")
        .is_ok());
    }

    #[test]
    fn resilience_retry_budget_is_explicit_and_consistent_with_attempts() {
        let policy = ResilienceSpec {
            max_attempts: 3,
            initial_backoff_ms: 10,
            max_backoff_ms: 100,
            retry_budget_per_minute: 10,
            total_retry_budget_ms: 1000,
            breaker_failure_threshold: 3,
            breaker_cooldown_ms: 1000,
            max_in_flight: 10,
        };
        assert!(policy.validate().is_ok());
        let invalid = ResilienceSpec {
            total_retry_budget_ms: 0,
            ..policy
        };
        assert!(invalid.validate().is_err());
    }
}
