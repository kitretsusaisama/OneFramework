//! Persistent scheduler contract (KF13.04).
//!
//! The registry is configuration; this port owns schedule revisions, the next-fire
//! cursor, unique occurrences, claims, and fencing. Implementations must use their
//! database clock and must never infer ownership from a worker name alone.
use crate::ScheduleItem;
use serde::{Deserialize, Serialize};
use std::{future::Future, pin::Pin};
use uuid::Uuid;

pub type ScheduleFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, ScheduleStoreError>> + Send + 'a>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum MisfirePolicy {
    /// Ignore occurrences older than the grace window; occurrences inside it fire.
    Skip { grace_ms: u64 },
    /// Coalesce an arbitrarily long outage into the latest due occurrence.
    FireOnce,
    /// Replay at most `max_occurrences` oldest missed occurrences per scan.
    CatchUp { max_occurrences: u16 },
}

impl Default for MisfirePolicy {
    fn default() -> Self {
        Self::FireOnce
    }
}

impl MisfirePolicy {
    pub fn validate(self) -> Result<(), ScheduleStoreError> {
        match self {
            Self::Skip { grace_ms } if grace_ms > 86_400_000 => {
                Err(ScheduleStoreError::new("misfire grace exceeds 24 hours"))
            }
            Self::CatchUp { max_occurrences } if max_occurrences == 0 || max_occurrences > 1024 => {
                Err(ScheduleStoreError::new(
                    "catch-up limit must be between 1 and 1024",
                ))
            }
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduleOccurrenceClaim {
    pub occurrence_id: Uuid,
    pub job_id: Uuid,
    pub schedule_key: String,
    pub schedule_version: u64,
    pub definition_digest: String,
    pub scheduled_for_epoch_ms: u64,
    pub item: ScheduleItem,
    pub claim_token: Uuid,
    pub fence_epoch: u64,
    pub lease_expires_at_epoch_ms: u64,
    pub attempt_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduleRegistration {
    pub schedule_key: String,
    pub schedule_version: u64,
    pub definition_digest: String,
    pub next_fire_at_epoch_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduleStoreError {
    pub message: String,
}

impl ScheduleStoreError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}
impl std::fmt::Display for ScheduleStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for ScheduleStoreError {}

/// Database-backed scheduling. `register` is idempotent for an identical
/// definition. A changed definition increments an immutable revision and resets
/// only the revision's next-fire cursor; prior occurrence rows remain replayable.
pub trait DurableScheduleStore: Send + Sync {
    fn register<'a>(&'a self, item: ScheduleItem) -> ScheduleFuture<'a, ScheduleRegistration>;
    fn claim_due<'a>(
        &'a self,
        worker_id: &'a str,
        limit: u16,
        lease_ms: u64,
    ) -> ScheduleFuture<'a, Vec<ScheduleOccurrenceClaim>>;
    fn renew<'a>(
        &'a self,
        claim: &'a ScheduleOccurrenceClaim,
        lease_ms: u64,
    ) -> ScheduleFuture<'a, ScheduleOccurrenceClaim>;
    fn mark_published<'a>(&'a self, claim: &'a ScheduleOccurrenceClaim) -> ScheduleFuture<'a, ()>;
    fn mark_failed<'a>(
        &'a self,
        claim: &'a ScheduleOccurrenceClaim,
        retry_after_ms: u64,
        error: &'a str,
    ) -> ScheduleFuture<'a, ()>;
}

/// Deterministic bounded materialization policy shared by the SQL adapters.
/// Returns occurrence timestamps to insert and the next cursor. Cursor progress
/// is bounded so pathological outages cannot monopolize one scheduler transaction.
pub fn materialize_due(
    item: &ScheduleItem,
    first_due_ms: u64,
    now_ms: u64,
) -> Result<(Vec<u64>, u64), ScheduleStoreError> {
    item.misfire_policy.validate()?;
    if first_due_ms > now_ms {
        return Ok((Vec::new(), first_due_ms));
    }
    let mut due = Vec::new();
    let mut cursor = first_due_ms;
    for _ in 0..10_000 {
        if cursor > now_ms {
            break;
        }
        due.push(cursor);
        let seconds = i64::try_from(cursor / 1000)
            .map_err(|_| ScheduleStoreError::new("schedule timestamp overflow"))?;
        let from = time::OffsetDateTime::from_unix_timestamp(seconds).map_err(|_| {
            ScheduleStoreError::new("schedule timestamp is outside supported range")
        })?;
        let next = item
            .next_run(from)
            .map_err(|error| ScheduleStoreError::new(error.public_message))?;
        let next_ms = u64::try_from(next.unix_timestamp())
            .ok()
            .and_then(|s| s.checked_mul(1000))
            .ok_or_else(|| ScheduleStoreError::new("next schedule timestamp overflow"))?;
        if next_ms <= cursor {
            return Err(ScheduleStoreError::new(
                "schedule next-run function did not advance",
            ));
        }
        cursor = next_ms;
    }
    let mut emit: Vec<u64> = match item.misfire_policy {
        MisfirePolicy::Skip { grace_ms } => due
            .into_iter()
            .filter(|at| now_ms.saturating_sub(*at) <= grace_ms)
            .collect(),
        MisfirePolicy::FireOnce => due.last().copied().into_iter().collect(),
        MisfirePolicy::CatchUp { max_occurrences } => {
            due.into_iter().take(max_occurrences as usize).collect()
        }
    };
    // For catch-up, preserve the first unmaterialized due occurrence as the next
    // cursor. For Skip/FireOnce, advance past the outage, even if the scan cap was hit.
    if let MisfirePolicy::CatchUp { max_occurrences } = item.misfire_policy {
        if emit.len() < max_occurrences as usize && cursor <= now_ms {
            // More than 10,000 occurrences remain; resume at this cursor next pass.
        } else if emit.len() >= max_occurrences as usize {
            cursor = emit.last().copied().unwrap_or(cursor);
            let seconds = i64::try_from(cursor / 1000)
                .map_err(|_| ScheduleStoreError::new("schedule timestamp overflow"))?;
            let from = time::OffsetDateTime::from_unix_timestamp(seconds).map_err(|_| {
                ScheduleStoreError::new("schedule timestamp is outside supported range")
            })?;
            cursor = u64::try_from(
                item.next_run(from)
                    .map_err(|e| ScheduleStoreError::new(e.public_message))?
                    .unix_timestamp(),
            )
            .ok()
            .and_then(|s| s.checked_mul(1000))
            .ok_or_else(|| ScheduleStoreError::new("next schedule timestamp overflow"))?;
        }
    }
    if cursor <= now_ms && !matches!(item.misfire_policy, MisfirePolicy::CatchUp { .. }) {
        // The 10k safety cap was reached. Continue from the current cursor on the
        // next tick rather than dropping unscanned occurrence history.
    }
    emit.sort_unstable();
    emit.dedup();
    Ok((emit, cursor))
}

pub fn occurrence_identity(
    schedule_key: &str,
    version: u64,
    scheduled_for_ms: u64,
) -> (Uuid, Uuid) {
    let identity =
        format!("kelson.schedule.occurrence.v1|{schedule_key}|{version}|{scheduled_for_ms}");
    let occurrence = Uuid::new_v5(&Uuid::NAMESPACE_URL, identity.as_bytes());
    let job = Uuid::new_v5(&Uuid::NAMESPACE_OID, format!("{identity}|job").as_bytes());
    (occurrence, job)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ScheduleSpec;

    fn item(policy: MisfirePolicy) -> ScheduleItem {
        ScheduleItem {
            name: "billing-close".into(),
            operation: "billing.close-day".into(),
            spec: ScheduleSpec::Interval { secs: 10 },
            enabled: true,
            misfire_policy: policy,
            ..ScheduleItem::default()
        }
    }

    #[test]
    fn fire_once_coalesces_missed_occurrences_and_advances_cursor() {
        let (emit, next) = materialize_due(&item(MisfirePolicy::FireOnce), 1_000, 35_000).unwrap();
        assert_eq!(emit, vec![31_000]);
        assert_eq!(next, 41_000);
    }

    #[test]
    fn catch_up_is_bounded_and_leaves_the_first_unprocessed_cursor() {
        let (emit, next) = materialize_due(
            &item(MisfirePolicy::CatchUp { max_occurrences: 2 }),
            1_000,
            35_000,
        )
        .unwrap();
        assert_eq!(emit, vec![1_000, 11_000]);
        assert_eq!(next, 21_000);
    }

    #[test]
    fn skip_policy_only_emits_occurrences_inside_grace_window() {
        let (emit, next) = materialize_due(
            &item(MisfirePolicy::Skip { grace_ms: 15_000 }),
            1_000,
            35_000,
        )
        .unwrap();
        assert_eq!(emit, vec![21_000, 31_000]);
        assert_eq!(next, 41_000);
    }

    #[test]
    fn occurrence_and_job_identity_are_stable_but_revision_sensitive() {
        let first = occurrence_identity("billing-close", 1, 123_000);
        assert_eq!(first, occurrence_identity("billing-close", 1, 123_000));
        assert_ne!(first, occurrence_identity("billing-close", 2, 123_000));
        assert_ne!(first.1, occurrence_identity("billing-close", 1, 124_000).1);
    }

    #[test]
    fn invalid_misfire_limits_are_rejected() {
        assert!(MisfirePolicy::CatchUp { max_occurrences: 0 }
            .validate()
            .is_err());
        assert!(MisfirePolicy::Skip {
            grace_ms: 86_400_001
        }
        .validate()
        .is_err());
    }
}
