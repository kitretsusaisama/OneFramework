//! Locale, timezone + deadline value types.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// IANA timezone for an execution (display + business-day semantics).
/// Validated name only; all kernel timestamps remain UTC instants (Clock).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TimeZone(String);

impl TimeZone {
    /// UTC — the safe default.
    pub fn utc() -> Self {
        Self("UTC".to_string())
    }

    /// Parse and validate an IANA-style name (e.g. `Asia/Kolkata`, `UTC`).
    pub fn parse(raw: impl Into<String>) -> Result<Self, crate::AppError> {
        let raw = raw.into();
        let ok = raw == "UTC"
            || (raw.split('/').count() >= 2
                && raw.split('/').all(|seg| {
                    !seg.is_empty()
                        && seg
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '+')
                }));
        if ok {
            Ok(Self(raw))
        } else {
            Err(crate::AppError::validation(format!(
                "invalid timezone {raw:?}: expected IANA name like Area/Location"
            )))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for TimeZone {
    fn default() -> Self {
        Self::utc()
    }
}

impl std::fmt::Display for TimeZone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Locale {
    /// BCP-47-ish tag, e.g. "en-IN".
    pub lang: String,
    /// IANA timezone, e.g. "Asia/Kolkata".
    pub timezone: String,
}

impl Default for Locale {
    fn default() -> Self {
        Self {
            lang: "en-IN".into(),
            timezone: "Asia/Kolkata".into(),
        }
    }
}

/// Execution deadline (absolute). The engine aborts work past the deadline
/// (`KSN_DEADLINE`), never silently.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deadline {
    #[serde(with = "time::serde::iso8601")]
    pub at: OffsetDateTime,
}

impl Deadline {
    pub fn from_timeout(now: OffsetDateTime, secs: u64) -> Self {
        Self {
            at: now + time::Duration::seconds(secs as i64),
        }
    }
    pub fn expired(&self, now: OffsetDateTime) -> bool {
        now >= self.at
    }
}

#[cfg(test)]
mod tests {
    //! RF09 item 5: golden wire vectors for the persisted wall-clock deadline.
    //!
    //! This type crosses process and host boundaries (an `ExecutionContext` is
    //! signed and re-verified), so its serialized form is a protocol, not an
    //! implementation detail. The `iso8601` `#[serde(with = ...)]` on `at` is the
    //! only thing keeping a deadline a timestamp rather than a number; without
    //! this vector, flipping that attribute would silently change every persisted
    //! deadline with no test failing.
    use super::*;
    use time::macros::datetime;

    #[test]
    fn the_persisted_deadline_is_the_iso8601_form_time_emits() {
        let deadline = Deadline {
            at: datetime!(2026-01-02 03:04:05 UTC),
        };
        let json = serde_json::to_string(&deadline).unwrap();
        // `time::serde::iso8601` (the well-known `Iso8601` format) writes a
        // signed, zero-padded six-digit year and full nanosecond precision —
        // NOT the plain `2026-01-02T03:04:05Z` an RFC3339 consumer might expect.
        // Pinning the literal means a `time` upgrade that changes the format, or
        // a swap to `time::serde::rfc3339`, cannot ship silently.
        assert_eq!(json, r#"{"at":"+002026-01-02T03:04:05.000000000Z"}"#);
    }

    #[test]
    fn a_persisted_deadline_round_trips_without_losing_the_instant() {
        let deadline = Deadline {
            at: datetime!(2026-11-28 19:30:00 UTC),
        };
        let json = serde_json::to_string(&deadline).unwrap();
        let back: Deadline = serde_json::from_str(&json).unwrap();
        assert_eq!(back, deadline);
    }

    #[test]
    fn expiry_is_inclusive_and_uses_the_same_clock_as_the_value() {
        let at = datetime!(2026-01-02 03:04:05 UTC);
        let deadline = Deadline { at };
        assert!(!deadline.expired(at - time::Duration::nanoseconds(1)));
        assert!(deadline.expired(at), "the instant itself is expired");
        assert!(deadline.expired(at + time::Duration::seconds(1)));
    }

    #[test]
    fn a_timeout_is_measured_from_the_clock_it_is_given() {
        let now = datetime!(2026-01-02 03:04:05 UTC);
        assert_eq!(
            Deadline::from_timeout(now, 30).at,
            now + time::Duration::seconds(30)
        );
        assert_eq!(
            Deadline::from_timeout(now, 0).at,
            now,
            "a zero budget expires at `now`"
        );
    }
}
