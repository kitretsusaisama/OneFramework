//! Failure classification and exponential retry engine (P4.5).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    /// Temporary infrastructure or network failure (retry with backoff).
    Retryable,
    /// Permanent error (e.g. malformed payload, unknown schema version); move to dead-letter.
    Permanent,
    /// Downstream broker or rate limit; back off or follow explicit retry-after hint.
    RateLimited,
    /// Network timeout after request dispatched; outcome uncertain (retry with idempotency).
    UnknownOutcome,
}

#[derive(Debug, Clone)]
pub struct RetryPolicy {
    pub max_attempts: u32,
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
    pub jitter_factor: f64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 10,
            base_delay_ms: 100,
            max_delay_ms: 30_000,
            jitter_factor: 0.25,
        }
    }
}

pub struct FailureClassifier;

impl FailureClassifier {
    /// Classifies an error string or message into a structured FailureKind.
    pub fn classify(error_message: &str) -> FailureKind {
        let msg = error_message.to_lowercase();
        if msg.contains("429") || msg.contains("rate limit") || msg.contains("throttl") {
            FailureKind::RateLimited
        } else if msg.contains("poison")
            || msg.contains("malformed")
            || msg.contains("schema unknown")
            || msg.contains("unsupported version")
            || msg.contains("validation")
        {
            FailureKind::Permanent
        } else if msg.contains("timed out")
            || msg.contains("deadline exceeded")
            || msg.contains("timeout")
        {
            FailureKind::UnknownOutcome
        } else {
            FailureKind::Retryable
        }
    }

    /// Computes the next retry delay in milliseconds with exponential backoff and jitter.
    pub fn calculate_backoff(policy: &RetryPolicy, attempt: u32) -> u64 {
        let exp = 2u64.saturating_pow(attempt.min(10));
        let base = policy
            .base_delay_ms
            .saturating_mul(exp)
            .min(policy.max_delay_ms);

        // Apply bounded jitter
        let jitter_range = (base as f64 * policy.jitter_factor) as u64;
        if jitter_range == 0 {
            return base;
        }

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(42);
        let jitter = nanos % (jitter_range + 1);
        base.saturating_add(jitter).min(policy.max_delay_ms)
    }

    /// Evaluates if an event should be retried or transitioned to dead-letter.
    pub fn should_retry(policy: &RetryPolicy, kind: FailureKind, current_attempt: u32) -> bool {
        match kind {
            FailureKind::Permanent => false,
            FailureKind::Retryable | FailureKind::RateLimited => {
                current_attempt < policy.max_attempts
            }
            // Unknown outcome is NOT safe to redeliver without an explicit broker
            // idempotency guarantee. RelayWorker must transition it to Indeterminate.
            FailureKind::UnknownOutcome => false,
        }
    }
}
