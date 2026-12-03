//! Monotonic clock abstraction (zero wall-clock drift, mockable for test determinism).

use std::time::Duration;
use time::OffsetDateTime;

/// Monotonic instant for duration measurements without wall-clock skew.
///
/// Not serializable for the same reason as [`crate::deadline::Deadline`]: a
/// monotonic tick has no cross-process epoch.
///
/// ```compile_fail
/// fn needs_serde<T: serde::Serialize>() {}
/// needs_serde::<kernel::clock::MonotonicInstant>();
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MonotonicInstant(pub std::time::Instant);

impl MonotonicInstant {
    pub fn now() -> Self {
        Self(std::time::Instant::now())
    }

    pub fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }
}

/// System clock interface for timestamp generation.
pub trait Clock: Send + Sync {
    /// Returns the current UTC timestamp.
    fn now_utc(&self) -> OffsetDateTime;

    /// Returns the current monotonic instant.
    fn now_monotonic(&self) -> MonotonicInstant;
}

/// Default standard system clock.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_utc(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn now_monotonic(&self) -> MonotonicInstant {
        MonotonicInstant::now()
    }
}
