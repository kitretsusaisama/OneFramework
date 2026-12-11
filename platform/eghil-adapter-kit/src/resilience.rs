//! Operation-aware retry, circuit-breaker and bulkhead primitives.
//!
//! These primitives do not retry automatically. Callers must apply the
//! operation's manifest contract and share one RetryBudget across all layers.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eghil_foundation::AppError;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::contract::{IdempotencyGuarantee, OperationSemantics, ResilienceSpec, RetrySafety};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryDenial {
    NotRetryable,
    UnsafeOperation,
    MissingIdempotencyKey,
    AmbiguousOutcome,
    AttemptsExhausted,
    BudgetExhausted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryDecision {
    RetryAfter(Duration),
    ReconcileFirst,
    Refuse(RetryDenial),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryPolicy {
    pub max_attempts: u32,
    pub initial_backoff: Duration,
    pub max_backoff: Duration,
    pub total_retry_budget: Duration,
}

impl RetryPolicy {
    pub fn from_spec(spec: &ResilienceSpec) -> Result<Self, AppError> {
        spec.validate().map_err(AppError::validation)?;
        let policy = Self {
            max_attempts: spec.max_attempts,
            initial_backoff: Duration::from_millis(spec.initial_backoff_ms),
            max_backoff: Duration::from_millis(spec.max_backoff_ms),
            total_retry_budget: Duration::from_millis(spec.total_retry_budget_ms),
        };
        policy.validate()?;
        Ok(policy)
    }

    pub fn validate(&self) -> Result<(), AppError> {
        if !(1..=8).contains(&self.max_attempts)
            || self.initial_backoff > self.max_backoff
            || self.max_backoff > Duration::from_secs(300)
            || self.total_retry_budget > Duration::from_secs(600)
            || (self.max_attempts > 1 && self.total_retry_budget.is_zero())
            || (self.max_attempts == 1 && !self.total_retry_budget.is_zero())
        {
            return Err(AppError::validation("invalid adapter retry policy bounds"));
        }
        Ok(())
    }

    /// `attempt` is 1-based and includes the initial request.
    pub fn decide(
        &self,
        semantics: &OperationSemantics,
        attempt: u32,
        retryable_error: bool,
        ambiguous_outcome: bool,
        has_idempotency_key: bool,
        elapsed: Duration,
    ) -> RetryDecision {
        // Reconciliation is not another execution attempt. An ambiguous
        // outcome must be surfaced even when the retry ceiling/budget is
        // exhausted, and even when the provider error is not itself retryable.
        // Otherwise the final attempt could commit an external effect and the
        // runtime would suppress the only signal that can resolve its outcome.
        if ambiguous_outcome {
            return match semantics.retry_safety {
                RetrySafety::ReconcileAfterAmbiguous if has_idempotency_key => {
                    RetryDecision::ReconcileFirst
                }
                RetrySafety::ReconcileAfterAmbiguous => {
                    RetryDecision::Refuse(RetryDenial::MissingIdempotencyKey)
                }
                _ => RetryDecision::Refuse(RetryDenial::AmbiguousOutcome),
            };
        }
        if !retryable_error {
            return RetryDecision::Refuse(RetryDenial::NotRetryable);
        }
        if attempt >= self.max_attempts {
            return RetryDecision::Refuse(RetryDenial::AttemptsExhausted);
        }
        if elapsed >= self.total_retry_budget {
            return RetryDecision::Refuse(RetryDenial::BudgetExhausted);
        }
        match semantics.retry_safety {
            RetrySafety::Never => return RetryDecision::Refuse(RetryDenial::UnsafeOperation),
            RetrySafety::IdempotentOnly | RetrySafety::Safe
                if semantics.idempotency == IdempotencyGuarantee::None =>
            {
                return RetryDecision::Refuse(RetryDenial::UnsafeOperation)
            }
            RetrySafety::IdempotencyKeyRequired if !has_idempotency_key => {
                return RetryDecision::Refuse(RetryDenial::MissingIdempotencyKey)
            }
            RetrySafety::ReconcileAfterAmbiguous => {
                return RetryDecision::Refuse(RetryDenial::UnsafeOperation)
            }
            _ => {}
        }
        let shift = attempt.saturating_sub(1).min(20);
        let multiplier = 1u32.checked_shl(shift).unwrap_or(u32::MAX);
        let delay = self
            .initial_backoff
            .saturating_mul(multiplier)
            .min(self.max_backoff);
        if elapsed.saturating_add(delay) > self.total_retry_budget {
            return RetryDecision::Refuse(RetryDenial::BudgetExhausted);
        }
        RetryDecision::RetryAfter(delay)
    }
}

/// Process-local strict sliding-window counter. Multi-process deployments
/// must use a shared coordinator or explicitly accept per-process multiplication.
struct RetryBudgetState {
    attempts: VecDeque<Instant>,
}

pub struct RetryBudget {
    capacity: u32,
    window: Duration,
    state: Mutex<RetryBudgetState>,
}

impl RetryBudget {
    pub fn from_spec(spec: &ResilienceSpec) -> Result<Option<Arc<Self>>, AppError> {
        spec.validate().map_err(AppError::validation)?;
        if spec.retry_budget_per_minute == 0 {
            return Ok(None);
        }
        Self::new(spec.retry_budget_per_minute, Duration::from_secs(60)).map(Some)
    }

    pub fn new(capacity: u32, window: Duration) -> Result<Arc<Self>, AppError> {
        if capacity == 0 || window.is_zero() || window > Duration::from_secs(3600) {
            return Err(AppError::validation("invalid retry budget capacity/window"));
        }
        Ok(Arc::new(Self {
            capacity,
            window,
            state: Mutex::new(RetryBudgetState {
                attempts: VecDeque::with_capacity(capacity as usize),
            }),
        }))
    }

    pub fn try_take(&self) -> bool {
        let now = Instant::now();
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        while state
            .attempts
            .front()
            .map(|at| now.saturating_duration_since(*at) >= self.window)
            .unwrap_or(false)
        {
            state.attempts.pop_front();
        }
        if state.attempts.len() >= self.capacity as usize {
            return false;
        }
        state.attempts.push_back(now);
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakerState {
    Closed,
    Open,
    HalfOpen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BreakerPermit {
    epoch: u64,
    probe: bool,
}

struct BreakerInner {
    state: BreakerState,
    failures: u32,
    opened_at: Option<Instant>,
    probe_in_flight: bool,
    epoch: u64,
}

pub struct CircuitBreaker {
    failure_threshold: u32,
    cooldown: Duration,
    inner: Mutex<BreakerInner>,
}

impl CircuitBreaker {
    pub fn from_spec(spec: &ResilienceSpec) -> Result<Self, AppError> {
        spec.validate().map_err(AppError::validation)?;
        Self::new(
            spec.breaker_failure_threshold,
            Duration::from_millis(spec.breaker_cooldown_ms),
        )
    }

    pub fn new(failure_threshold: u32, cooldown: Duration) -> Result<Self, AppError> {
        if failure_threshold == 0 || cooldown.is_zero() || cooldown > Duration::from_secs(3600) {
            return Err(AppError::validation(
                "invalid adapter circuit-breaker configuration",
            ));
        }
        Ok(Self {
            failure_threshold,
            cooldown,
            inner: Mutex::new(BreakerInner {
                state: BreakerState::Closed,
                failures: 0,
                opened_at: None,
                probe_in_flight: false,
                epoch: 0,
            }),
        })
    }

    pub fn state(&self) -> BreakerState {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if inner.state == BreakerState::Open
            && inner
                .opened_at
                .map(|at| at.elapsed() >= self.cooldown)
                .unwrap_or(false)
        {
            inner.state = BreakerState::HalfOpen;
            inner.probe_in_flight = false;
        }
        inner.state
    }

    pub fn try_acquire(&self) -> Result<BreakerPermit, AppError> {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if inner.state == BreakerState::Open
            && inner
                .opened_at
                .map(|at| at.elapsed() >= self.cooldown)
                .unwrap_or(false)
        {
            inner.state = BreakerState::HalfOpen;
            inner.probe_in_flight = false;
        }
        match inner.state {
            BreakerState::Closed => Ok(BreakerPermit {
                epoch: inner.epoch,
                probe: false,
            }),
            BreakerState::Open => Err(AppError::cap_limit("adapter circuit breaker is open")),
            BreakerState::HalfOpen if !inner.probe_in_flight => {
                inner.probe_in_flight = true;
                Ok(BreakerPermit {
                    epoch: inner.epoch,
                    probe: true,
                })
            }
            BreakerState::HalfOpen => Err(AppError::cap_limit(
                "adapter circuit breaker probe is already in flight",
            )),
        }
    }

    pub fn record_success(&self, permit: BreakerPermit) {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if permit.epoch != inner.epoch {
            return; // late completion from an older breaker epoch
        }
        inner.failures = 0;
        inner.state = BreakerState::Closed;
        inner.opened_at = None;
        inner.probe_in_flight = false;
    }

    pub fn record_failure(&self, permit: BreakerPermit) {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if permit.epoch != inner.epoch {
            return;
        }
        if permit.probe || inner.state == BreakerState::HalfOpen {
            inner.state = BreakerState::Open;
            inner.opened_at = Some(Instant::now());
            inner.probe_in_flight = false;
            inner.failures = self.failure_threshold;
            inner.epoch = inner.epoch.saturating_add(1);
            return;
        }
        inner.failures = inner.failures.saturating_add(1);
        if inner.failures >= self.failure_threshold {
            inner.state = BreakerState::Open;
            inner.opened_at = Some(Instant::now());
            inner.epoch = inner.epoch.saturating_add(1);
        }
    }
}

/// Fail-fast bounded concurrency. No unbounded waiter queue is created.
pub struct Bulkhead {
    permits: Arc<Semaphore>,
}

pub struct BulkheadPermit {
    _permit: OwnedSemaphorePermit,
}

impl Bulkhead {
    pub fn from_spec(spec: &ResilienceSpec) -> Result<Self, AppError> {
        spec.validate().map_err(AppError::validation)?;
        Self::new(spec.max_in_flight)
    }

    pub fn new(max_in_flight: u32) -> Result<Self, AppError> {
        if max_in_flight == 0 || max_in_flight > 100_000 {
            return Err(AppError::validation(
                "bulkhead max_in_flight must be within 1..=100000",
            ));
        }
        Ok(Self {
            permits: Arc::new(Semaphore::new(max_in_flight as usize)),
        })
    }

    pub fn try_acquire(&self) -> Result<BulkheadPermit, AppError> {
        self.permits
            .clone()
            .try_acquire_owned()
            .map(|permit| BulkheadPermit { _permit: permit })
            .map_err(|_| AppError::cap_limit("adapter bulkhead is saturated"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{
        CancellationGuarantee, ConsistencyGuarantee, DurabilityGuarantee, FailureMode,
        OrderingGuarantee,
    };

    fn semantics(
        retry_safety: RetrySafety,
        idempotency: IdempotencyGuarantee,
    ) -> OperationSemantics {
        OperationSemantics {
            timeout_ms: 1000,
            consistency: ConsistencyGuarantee::Strong,
            ordering: OrderingGuarantee::PerKey,
            durability: DurabilityGuarantee::Persistent,
            idempotency,
            cancellation: CancellationGuarantee::Cooperative,
            retry_safety,
            failure_modes: vec![FailureMode::Timeout],
        }
    }

    #[test]
    fn never_retries_ambiguous_non_idempotent_send() {
        let p = RetryPolicy {
            max_attempts: 3,
            initial_backoff: Duration::from_millis(10),
            max_backoff: Duration::from_millis(100),
            total_retry_budget: Duration::from_secs(1),
        };
        assert_eq!(
            p.decide(
                &semantics(RetrySafety::Never, IdempotencyGuarantee::None),
                1,
                true,
                true,
                false,
                Duration::ZERO
            ),
            RetryDecision::Refuse(RetryDenial::AmbiguousOutcome)
        );
    }

    #[test]
    fn requires_key_for_key_backed_retry() {
        let p = RetryPolicy {
            max_attempts: 3,
            initial_backoff: Duration::from_millis(10),
            max_backoff: Duration::from_millis(100),
            total_retry_budget: Duration::from_secs(1),
        };
        assert_eq!(
            p.decide(
                &semantics(
                    RetrySafety::IdempotencyKeyRequired,
                    IdempotencyGuarantee::CallerKey
                ),
                1,
                true,
                false,
                false,
                Duration::ZERO
            ),
            RetryDecision::Refuse(RetryDenial::MissingIdempotencyKey)
        );
    }

    #[test]
    fn ambiguous_reconciliation_requires_a_deduplication_key() {
        let p = RetryPolicy {
            max_attempts: 3,
            initial_backoff: Duration::from_millis(10),
            max_backoff: Duration::from_millis(100),
            total_retry_budget: Duration::from_secs(1),
        };
        let op = semantics(
            RetrySafety::ReconcileAfterAmbiguous,
            IdempotencyGuarantee::ConsumerDeduplication,
        );
        assert_eq!(
            p.decide(&op, 1, true, true, false, Duration::ZERO),
            RetryDecision::Refuse(RetryDenial::MissingIdempotencyKey)
        );
        assert_eq!(
            p.decide(&op, 1, true, true, true, Duration::ZERO),
            RetryDecision::ReconcileFirst
        );
    }

    #[test]
    fn retry_budget_caps_shared_attempts() {
        let budget = RetryBudget::new(2, Duration::from_secs(60)).unwrap();
        assert!(budget.try_take());
        assert!(budget.try_take());
        assert!(!budget.try_take());
    }

    #[test]
    fn retry_budget_releases_capacity_after_a_strict_sliding_window() {
        let budget = RetryBudget::new(1, Duration::from_millis(100)).unwrap();
        assert!(budget.try_take());
        assert!(!budget.try_take());
        std::thread::sleep(Duration::from_millis(110));
        assert!(budget.try_take());
    }

    #[test]
    fn half_open_breaker_allows_exactly_one_probe() {
        let breaker = CircuitBreaker::new(1, Duration::from_millis(1)).unwrap();
        let permit = breaker.try_acquire().unwrap();
        breaker.record_failure(permit);
        std::thread::sleep(Duration::from_millis(3));
        let probe = breaker.try_acquire().unwrap();
        assert!(breaker.try_acquire().is_err());
        breaker.record_success(probe);
        assert_eq!(breaker.state(), BreakerState::Closed);
    }

    #[test]
    fn bulkhead_is_fail_fast_and_bounded() {
        let bulkhead = Bulkhead::new(1).unwrap();
        let first = bulkhead.try_acquire().unwrap();
        assert!(bulkhead.try_acquire().is_err());
        drop(first);
        assert!(bulkhead.try_acquire().is_ok());
    }
}
