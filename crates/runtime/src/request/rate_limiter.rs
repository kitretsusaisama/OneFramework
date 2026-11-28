//! Token-bucket rate limiter for multi-tenant and per-client traffic control (DoS-001, MNC-054).
//!
//! Provides granular token-bucket rate limiting with configurable capacity and refill rate.
//! Protects against resource exhaustion and denial of service attacks.

use kernel::error::{AppError, ErrorCategory};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;

/// Configuration for a token bucket rate limiter tier.
#[derive(Debug, Clone, Copy)]
pub struct RateLimitConfig {
    pub capacity: u64,
    pub refill_rate_per_sec: f64,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            capacity: 100,
            refill_rate_per_sec: 20.0,
        }
    }
}

/// Internal state of an individual token bucket.
#[derive(Debug)]
struct BucketState {
    tokens: f64,
    last_refill: Instant,
    capacity: f64,
    refill_rate_per_sec: f64,
}

impl BucketState {
    fn new(capacity: u64, refill_rate_per_sec: f64) -> Self {
        Self {
            tokens: capacity as f64,
            last_refill: Instant::now(),
            capacity: capacity as f64,
            refill_rate_per_sec,
        }
    }

    fn refill(&mut self, now: Instant) {
        let elapsed = now.duration_since(self.last_refill).as_secs_f64();
        let added_tokens = elapsed * self.refill_rate_per_sec;
        self.tokens = (self.tokens + added_tokens).min(self.capacity);
        self.last_refill = now;
    }

    fn try_consume(&mut self, tokens: u64, now: Instant) -> Result<RateLimitReceipt, u64> {
        self.refill(now);
        let requested = tokens as f64;
        if self.tokens >= requested {
            self.tokens -= requested;
            Ok(RateLimitReceipt {
                allowed: true,
                remaining_tokens: self.tokens.floor() as u64,
                reset_after_ms: 0,
            })
        } else {
            let deficit = requested - self.tokens;
            let wait_secs = deficit / self.refill_rate_per_sec;
            let wait_ms = (wait_secs * 1000.0).ceil() as u64;
            Err(wait_ms.max(1))
        }
    }
}

/// Information returned after an evaluation by the rate limiter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateLimitReceipt {
    pub allowed: bool,
    pub remaining_tokens: u64,
    pub reset_after_ms: u64,
}

/// Thread-safe multi-tenant token-bucket rate limiter.
#[derive(Clone)]
pub struct RateLimiter {
    default_config: RateLimitConfig,
    buckets: Arc<RwLock<HashMap<String, BucketState>>>,
}

impl RateLimiter {
    pub fn new(capacity: u64, refill_rate_per_sec: f64) -> Self {
        Self {
            default_config: RateLimitConfig {
                capacity,
                refill_rate_per_sec,
            },
            buckets: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Evaluates and consumes tokens for a specific key (e.g. tenant or client IP).
    ///
    /// Returns `Ok(RateLimitReceipt)` if permitted, or `Err(AppError)` with HTTP 429
    /// / ResourceExhausted semantics and retry-after duration if exceeded.
    pub async fn check_and_consume(
        &self,
        key: &str,
        cost: u64,
    ) -> Result<RateLimitReceipt, AppError> {
        let now = Instant::now();
        let mut lock = self.buckets.write().await;
        let bucket = lock.entry(key.to_string()).or_insert_with(|| {
            BucketState::new(
                self.default_config.capacity,
                self.default_config.refill_rate_per_sec,
            )
        });

        match bucket.try_consume(cost, now) {
            Ok(receipt) => Ok(receipt),
            Err(wait_ms) => Err(AppError::new(
                "RATE_LIMIT_EXCEEDED",
                format!("Rate limit exceeded for {key}; retry after {wait_ms}ms"),
                ErrorCategory::ResourceExhausted,
            )),
        }
    }

    /// Resets the bucket for a specific key.
    pub async fn reset(&self, key: &str) {
        let mut lock = self.buckets.write().await;
        lock.remove(key);
    }
}
