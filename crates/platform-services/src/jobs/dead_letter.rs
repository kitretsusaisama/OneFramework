//! Dead-letter queue tracking for permanently failed jobs.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeadLetterEntry {
    pub job_id: Uuid,
    pub failure_reason: String,
    pub attempts: u32,
    pub failed_at: OffsetDateTime,
}

impl DeadLetterEntry {
    pub fn new(job_id: Uuid, reason: impl Into<String>, attempts: u32) -> Self {
        Self {
            job_id,
            failure_reason: reason.into(),
            attempts,
            failed_at: OffsetDateTime::now_utc(),
        }
    }
}
