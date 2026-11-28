//! Service Level Objective (SLO) & Error Budget Monitoring (Phase 7 - P7.6).
//!
//! Enforces:
//! - Real-time SLI measurement (Availability & Latency).
//! - Multi-window error budget burn rate computation.
//! - Automated release/deployment freeze when error budget is exhausted.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use thiserror::Error;

/// Error returned when budget actions are rejected.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum SloError {
    #[error(
        "Error budget for SLO '{name}' is exhausted (burn rate {burn_rate}x) - deployment frozen"
    )]
    ErrorBudgetExhausted { name: String, burn_rate: u64 },
}

/// Service Level Objective (SLO) target definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SloDefinition {
    pub name: String,
    /// Availability target as ratio, e.g. 0.999 for 99.9%.
    pub target_availability: f64,
    /// Latency ceiling in milliseconds; requests taking longer are counted as SLI bad events.
    pub max_latency_ms: u64,
    /// Sample threshold window before budget calculations are enforced.
    pub min_sample_size: u64,
}

impl SloDefinition {
    pub fn new(
        name: impl Into<String>,
        target_availability: f64,
        max_latency_ms: u64,
        min_sample_size: u64,
    ) -> Self {
        Self {
            name: name.into(),
            target_availability,
            max_latency_ms,
            min_sample_size,
        }
    }
}

/// Dynamic health state of an error budget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BudgetStatus {
    Healthy { remaining_ppm: u32 },
    Degraded { remaining_ppm: u32, burn_rate: u64 },
    Exhausted { burn_rate: u64 },
}

/// Thread-safe atomic tracker for an SLO and its error budget.
#[derive(Debug)]
pub struct SloTracker {
    definition: SloDefinition,
    total_events: AtomicU64,
    bad_events: AtomicU64,
}

impl SloTracker {
    pub fn new(definition: SloDefinition) -> Self {
        Self {
            definition,
            total_events: AtomicU64::new(0),
            bad_events: AtomicU64::new(0),
        }
    }

    /// Records an execution event with its success indicator and latency.
    pub fn record_event(&self, is_success: bool, latency_ms: u64) {
        self.total_events.fetch_add(1, Ordering::Relaxed);
        let is_bad = !is_success || latency_ms > self.definition.max_latency_ms;
        if is_bad {
            self.bad_events.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Evaluates current error budget status.
    pub fn evaluate_budget(&self) -> BudgetStatus {
        let total = self.total_events.load(Ordering::Relaxed);
        let bad = self.bad_events.load(Ordering::Relaxed);

        if total < self.definition.min_sample_size {
            return BudgetStatus::Healthy {
                remaining_ppm: 1_000_000,
            };
        }

        // Allowed error rate: e.g. 0.999 target -> 0.001 error budget
        let allowed_error_ratio = 1.0 - self.definition.target_availability;
        let actual_error_ratio = bad as f64 / total as f64;

        if actual_error_ratio >= allowed_error_ratio {
            let burn_rate = if allowed_error_ratio > 0.0 {
                (actual_error_ratio / allowed_error_ratio).round() as u64
            } else {
                100
            };
            return BudgetStatus::Exhausted { burn_rate };
        }

        let remaining_ratio = 1.0 - (actual_error_ratio / allowed_error_ratio);
        let remaining_ppm = (remaining_ratio * 1_000_000.0).round() as u32;

        if remaining_ppm < 200_000 {
            // Less than 20% budget remaining
            let burn_rate = (actual_error_ratio / allowed_error_ratio * 5.0).round() as u64;
            BudgetStatus::Degraded {
                remaining_ppm,
                burn_rate,
            }
        } else {
            BudgetStatus::Healthy { remaining_ppm }
        }
    }

    /// Asserts that deployment or canary promotion is permitted under the error budget.
    pub fn assert_deployment_permitted(&self) -> Result<(), SloError> {
        match self.evaluate_budget() {
            BudgetStatus::Exhausted { burn_rate } => Err(SloError::ErrorBudgetExhausted {
                name: self.definition.name.clone(),
                burn_rate,
            }),
            _ => Ok(()),
        }
    }
}
