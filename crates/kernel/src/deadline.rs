//! Monotonic deadline primitive.
//!
//! A deadline is an absolute point on the monotonic clock after which work must
//! stop. It is deliberately built on [`MonotonicInstant`] rather than wall-clock
//! time so a clock jump (NTP correction, manual set) can neither extend nor
//! shorten a request's budget. ADR-0051 keeps the kernel free of async, so this
//! type only *describes* the deadline; the async owner (the serving plane) turns
//! [`Deadline::remaining`] into a `tokio::time` timeout and enforces it.

use crate::clock::MonotonicInstant;
use crate::error::AppError;
use std::time::Duration;

/// An absolute monotonic instant after which the bounded work is expired.
///
/// Deliberately not `Serialize`/`Deserialize`: a monotonic tick is meaningless
/// on another host or after a restart (it has no epoch), so persisting one would
/// write a number that decodes to nonsense. Persisted expiry is
/// `keel_core::Deadline`, an absolute wall-clock instant.
///
/// ```compile_fail
/// fn needs_serde<T: serde::Serialize>() {}
/// needs_serde::<kernel::deadline::Deadline>();
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Deadline {
    at: MonotonicInstant,
}

impl Deadline {
    /// A deadline `timeout` after `now`. A zero timeout is already expired at
    /// `now`, which is the fail-closed reading of "no time budget".
    pub fn from_timeout(now: MonotonicInstant, timeout: Duration) -> Self {
        Self::try_from_timeout(now, timeout)
            .expect("deadline duration exceeds the platform monotonic clock range")
    }

    /// Fallible constructor for durations originating from configuration or
    /// untrusted inputs. Overflow is an error rather than a process panic.
    pub fn try_from_timeout(now: MonotonicInstant, timeout: Duration) -> Result<Self, AppError> {
        now.0
            .checked_add(timeout)
            .map(|at| Self {
                at: MonotonicInstant(at),
            })
            .ok_or_else(|| AppError::validation("Deadline duration exceeds the supported range"))
    }

    /// The absolute instant this deadline expires at.
    pub fn at(&self) -> MonotonicInstant {
        self.at
    }

    /// Whether `now` is at or past the deadline.
    pub fn expired(&self, now: MonotonicInstant) -> bool {
        now >= self.at
    }

    /// Time left until the deadline, saturating at zero once expired so a caller
    /// can hand it straight to a timeout without an underflow.
    pub fn remaining(&self, now: MonotonicInstant) -> Duration {
        self.at.0.saturating_duration_since(now.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instant_plus(base: MonotonicInstant, d: Duration) -> MonotonicInstant {
        MonotonicInstant(base.0 + d)
    }

    #[test]
    fn a_fresh_deadline_is_not_expired_and_reports_its_budget() {
        let now = MonotonicInstant::now();
        let deadline = Deadline::from_timeout(now, Duration::from_millis(250));
        assert!(!deadline.expired(now));
        assert_eq!(deadline.remaining(now), Duration::from_millis(250));
        assert_eq!(deadline.at(), instant_plus(now, Duration::from_millis(250)));
    }

    #[test]
    fn expiry_is_inclusive_at_the_deadline_instant() {
        let now = MonotonicInstant::now();
        let deadline = Deadline::from_timeout(now, Duration::from_millis(100));
        let at = deadline.at();
        assert!(!deadline.expired(instant_plus(now, Duration::from_millis(99))));
        assert!(
            deadline.expired(at),
            "the deadline instant itself is expired"
        );
        assert!(deadline.expired(instant_plus(now, Duration::from_millis(101))));
    }

    #[test]
    fn remaining_saturates_at_zero_after_expiry() {
        let now = MonotonicInstant::now();
        let deadline = Deadline::from_timeout(now, Duration::from_millis(50));
        let later = instant_plus(now, Duration::from_millis(500));
        assert!(deadline.expired(later));
        assert_eq!(deadline.remaining(later), Duration::ZERO);
    }

    #[test]
    fn a_zero_timeout_is_already_expired() {
        let now = MonotonicInstant::now();
        let deadline = Deadline::from_timeout(now, Duration::ZERO);
        assert!(deadline.expired(now));
        assert_eq!(deadline.remaining(now), Duration::ZERO);
    }

    #[test]
    fn remaining_shrinks_as_time_advances() {
        let now = MonotonicInstant::now();
        let deadline = Deadline::from_timeout(now, Duration::from_millis(200));
        let mid = instant_plus(now, Duration::from_millis(80));
        assert_eq!(deadline.remaining(mid), Duration::from_millis(120));
    }

    #[test]
    fn excessive_timeout_is_rejected_without_panicking() {
        let now = MonotonicInstant::now();
        assert!(Deadline::try_from_timeout(now, Duration::MAX).is_err());
    }
}
