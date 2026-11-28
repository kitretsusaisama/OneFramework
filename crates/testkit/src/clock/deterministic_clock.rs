//! Deterministic implementation of the kernel wall/monotonic clock contract.

use kernel::clock::{Clock, MonotonicInstant};
use std::sync::Mutex;
use std::time::Duration;
use time::{Duration as TimeDuration, OffsetDateTime};

#[derive(Debug)]
struct ClockState {
    utc_now: OffsetDateTime,
    monotonic_elapsed: Duration,
}

/// Test clock with two deliberately separate notions of time.
///
/// `advance` advances wall and monotonic time by the same duration. `set_utc`
/// and the compatibility method `set_millis` adjust wall time only, which
/// lets tests simulate NTP/operator corrections without changing deadlines.
#[derive(Debug)]
pub struct DeterministicClock {
    monotonic_origin: std::time::Instant,
    state: Mutex<ClockState>,
}

impl DeterministicClock {
    /// Creates a clock at a Unix timestamp in milliseconds (legacy API).
    pub fn new(initial_millis: u64) -> Self {
        let nanos = i128::from(initial_millis) * 1_000_000;
        let utc_now = OffsetDateTime::from_unix_timestamp_nanos(nanos)
            .expect("initial test clock milliseconds must fit OffsetDateTime");
        Self::new_utc(utc_now)
    }

    /// Creates a clock from an explicit UTC timestamp.
    pub fn new_utc(initial_utc: OffsetDateTime) -> Self {
        Self {
            monotonic_origin: std::time::Instant::now(),
            state: Mutex::new(ClockState {
                utc_now: initial_utc,
                monotonic_elapsed: Duration::ZERO,
            }),
        }
    }

    /// Current wall-clock timestamp in Unix milliseconds, clamped to the
    /// representable unsigned range for compatibility with the previous API.
    pub fn now_millis(&self) -> u64 {
        let now = self.now_utc().unix_timestamp_nanos().div_euclid(1_000_000);
        now.clamp(0, i128::from(u64::MAX)) as u64
    }

    /// Advances wall and monotonic time atomically by exactly `duration`.
    pub fn advance(&self, duration: Duration) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let next_elapsed = state
            .monotonic_elapsed
            .checked_add(duration)
            .expect("deterministic monotonic clock overflow");
        let wall_delta = to_time_duration(duration);
        let next_utc = state
            .utc_now
            .checked_add(wall_delta)
            .expect("deterministic wall clock overflow");

        // Commit only after both time domains are checked.
        state.monotonic_elapsed = next_elapsed;
        state.utc_now = next_utc;
    }

    /// Sets wall time only. Existing monotonic deadlines are unaffected.
    pub fn set_utc(&self, utc_now: OffsetDateTime) {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .utc_now = utc_now;
    }

    /// Compatibility setter: changes wall-clock milliseconds only.
    pub fn set_millis(&self, millis: u64) {
        let nanos = i128::from(millis) * 1_000_000;
        let utc_now = OffsetDateTime::from_unix_timestamp_nanos(nanos)
            .expect("test clock milliseconds must fit OffsetDateTime");
        self.set_utc(utc_now);
    }
}

impl Clock for DeterministicClock {
    fn now_utc(&self) -> OffsetDateTime {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .utc_now
    }

    fn now_monotonic(&self) -> MonotonicInstant {
        let elapsed = self
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .monotonic_elapsed;
        let instant = self
            .monotonic_origin
            .checked_add(elapsed)
            .expect("deterministic monotonic instant exceeds platform range");
        MonotonicInstant(instant)
    }
}

fn to_time_duration(value: Duration) -> TimeDuration {
    let seconds = i64::try_from(value.as_secs()).expect("duration exceeds time crate range");
    TimeDuration::new(seconds, value.subsec_nanos() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::deadline::Deadline;

    #[test]
    fn advances_wall_and_monotonic_time_without_sleeping() {
        let initial = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let clock = DeterministicClock::new_utc(initial);
        let before = clock.now_monotonic();
        clock.advance(Duration::from_secs(5));

        assert_eq!(clock.now_utc(), initial + TimeDuration::seconds(5));
        assert_eq!(
            clock.now_monotonic().0.duration_since(before.0),
            Duration::from_secs(5)
        );
    }

    #[test]
    fn wall_clock_correction_does_not_move_monotonic_time() {
        let initial = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let clock = DeterministicClock::new_utc(initial);
        let before = clock.now_monotonic();
        clock.set_utc(initial - TimeDuration::hours(12));

        assert_eq!(clock.now_monotonic(), before);
        assert_eq!(clock.now_utc(), initial - TimeDuration::hours(12));
    }

    #[test]
    fn kernel_deadline_uses_monotonic_domain_only() {
        let initial = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let clock = DeterministicClock::new_utc(initial);
        let deadline = Deadline::from_timeout(clock.now_monotonic(), Duration::from_secs(10));
        clock.set_utc(initial - TimeDuration::days(2));
        assert!(!deadline.expired(clock.now_monotonic()));
        clock.advance(Duration::from_secs(10));
        assert!(deadline.expired(clock.now_monotonic()));
    }

    #[test]
    fn legacy_millisecond_api_remains_compatible() {
        let clock = DeterministicClock::new(1_700_000_000_000);
        assert_eq!(clock.now_millis(), 1_700_000_000_000);
        clock.advance(Duration::from_millis(250));
        assert_eq!(clock.now_millis(), 1_700_000_000_250);
        let monotonic = clock.now_monotonic();
        clock.set_millis(1_600_000_000_000);
        assert_eq!(clock.now_millis(), 1_600_000_000_000);
        assert_eq!(clock.now_monotonic(), monotonic);
    }
}
