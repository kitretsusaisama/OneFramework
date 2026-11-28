//! Job queue interface with worker lease fencing and idempotency.

use super::dead_letter::DeadLetterEntry;
use super::job_definition::JobDefinition;
use kernel::error::AppError;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// A claimed job with an associated fencing lease token and expiry (JOB-001).
#[derive(Debug, Clone)]
pub struct ClaimedJob {
    pub job: JobDefinition,
    pub lease_token: Uuid,
    pub lease_expires_at: OffsetDateTime,
}

#[derive(Default)]
struct QueueState {
    pending: VecDeque<JobDefinition>,
    active_leases: HashMap<Uuid, (Uuid, OffsetDateTime)>,
    seen_idempotency_keys: HashSet<String>,
    dead_letters: Vec<DeadLetterEntry>,
}

#[derive(Default)]
pub struct JobQueue {
    state: Mutex<QueueState>,
}

impl JobQueue {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(QueueState {
                pending: VecDeque::new(),
                active_leases: HashMap::new(),
                seen_idempotency_keys: HashSet::new(),
                dead_letters: Vec::new(),
            }),
        }
    }

    /// Enqueue a job, rejecting duplicates if idempotency_key was already enqueued.
    pub fn push(&self, job: JobDefinition) -> Result<(), AppError> {
        let mut guard = self.state.lock().unwrap();
        if let Some(ref key) = job.idempotency_key {
            if guard.seen_idempotency_keys.contains(key) {
                return Err(AppError::conflict(format!(
                    "Duplicate job with idempotency key '{key}' rejected"
                )));
            }
            guard.seen_idempotency_keys.insert(key.clone());
        }
        guard.pending.push_back(job);
        Ok(())
    }

    /// Claim up to `limit` jobs with a lease duration (JOB-001).
    pub fn claim_batch(&self, limit: usize, lease_duration: Duration) -> Vec<ClaimedJob> {
        let mut guard = self.state.lock().unwrap();
        let now = OffsetDateTime::now_utc();
        let mut claimed = Vec::new();

        while claimed.len() < limit && !guard.pending.is_empty() {
            if let Some(job) = guard.pending.pop_front() {
                let lease_token = Uuid::new_v4();
                let lease_expires_at = now + lease_duration;
                guard
                    .active_leases
                    .insert(job.id, (lease_token, lease_expires_at));
                claimed.push(ClaimedJob {
                    job,
                    lease_token,
                    lease_expires_at,
                });
            }
        }
        claimed
    }

    /// Acknowledge completion of a claimed job. Fails if the lease token does not match
    /// or if the lease has expired (stale worker fencing - JOB-001).
    pub fn acknowledge(&self, job_id: Uuid, lease_token: Uuid) -> Result<(), AppError> {
        let mut guard = self.state.lock().unwrap();
        let now = OffsetDateTime::now_utc();

        match guard.active_leases.get(&job_id) {
            Some(&(active_token, expires_at)) => {
                if active_token != lease_token {
                    return Err(AppError::conflict(
                        "Fencing violation: active lease token does not match worker lease",
                    ));
                }
                if now > expires_at {
                    guard.active_leases.remove(&job_id);
                    return Err(AppError::conflict(
                        "Fencing violation: worker lease has expired; job may be reclaimed",
                    ));
                }
                guard.active_leases.remove(&job_id);
                Ok(())
            }
            None => Err(AppError::not_found(format!(
                "No active lease found for job {job_id}"
            ))),
        }
    }

    /// Move a permanently failed job to the dead letter queue.
    pub fn dead_letter(&self, job_id: Uuid, reason: impl Into<String>, attempts: u32) {
        let mut guard = self.state.lock().unwrap();
        guard.active_leases.remove(&job_id);
        guard
            .dead_letters
            .push(DeadLetterEntry::new(job_id, reason, attempts));
    }

    pub fn dead_letters(&self) -> Vec<DeadLetterEntry> {
        let guard = self.state.lock().unwrap();
        guard.dead_letters.clone()
    }

    pub fn pending_count(&self) -> usize {
        let guard = self.state.lock().unwrap();
        guard.pending.len()
    }
}
