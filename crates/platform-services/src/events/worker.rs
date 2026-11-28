//! Lease-fenced outbox relay worker (KF-04 CONT-04).
//!
//! The worker claims a bounded number of records and publishes them with
//! bounded concurrency. Every in-flight record renews its own database lease;
//! an expired lease or lost publisher acknowledgement is Indeterminate, never
//! blindly retried.

use super::event_envelope::{EventEnvelope, EventId};
use super::outbox::{OutboxRecord, OutboxStorage, OutboxStorageError};
use super::publisher::{EventPublisher, PublishFailure, PublishFailureKind};
use super::retry::{FailureClassifier, FailureKind, RetryPolicy};
use kernel::error::AppError;
use kernel::identity::{CorrelationId, ExecutionId, TenantId};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct WorkerConfig {
    pub worker_id: String,
    /// Upper bound requested from the storage claim port.
    pub batch_size: usize,
    /// Maximum number of concurrently publishing events (always <= batch_size).
    pub max_in_flight: usize,
    pub lease_duration_ms: u64,
    pub poll_interval_ms: u64,
    /// Heartbeat cadence; must be comfortably below the delivery lease TTL.
    pub heartbeat_interval_ms: u64,
    /// Hard upper bound for one broker publish attempt. A timeout is ambiguous.
    pub publisher_timeout_ms: u64,
    pub retry_policy: RetryPolicy,
}

impl Default for WorkerConfig {
    fn default() -> Self {
        Self {
            worker_id: format!("relay-worker-{}", Uuid::now_v7()),
            batch_size: 20,
            max_in_flight: 8,
            lease_duration_ms: 30_000,
            poll_interval_ms: 100,
            heartbeat_interval_ms: 10_000,
            publisher_timeout_ms: 120_000,
            retry_policy: RetryPolicy::default(),
        }
    }
}

pub struct RelayWorker<S, P> {
    config: WorkerConfig,
    storage: Arc<S>,
    publisher: Arc<P>,
    running: Arc<AtomicBool>,
}

impl<S, P> RelayWorker<S, P>
where
    S: OutboxStorage + 'static,
    P: EventPublisher + 'static,
{
    pub fn new(config: WorkerConfig, storage: Arc<S>, publisher: Arc<P>) -> Self {
        Self {
            config,
            storage,
            publisher,
            running: Arc::new(AtomicBool::new(false)),
        }
    }

    fn validate_config(&self) -> Result<(), AppError> {
        if self.config.worker_id.trim().is_empty()
            || self.config.batch_size == 0
            || self.config.batch_size > 500
            || self.config.max_in_flight == 0
            || self.config.max_in_flight > self.config.batch_size
            || self.config.max_in_flight > 128
            || self.config.lease_duration_ms == 0
            || self.config.lease_duration_ms > 86_400_000
            || self.config.heartbeat_interval_ms == 0
            || self.config.publisher_timeout_ms == 0
            || self.config.heartbeat_interval_ms.saturating_mul(3) > self.config.lease_duration_ms
        {
            return Err(AppError::validation(
                "invalid relay worker configuration: batch 1..=500, max_in_flight 1..=min(batch,128), lease 1..=86400000ms, heartbeat <= one third of lease, and publisher deadline > 0 are required",
            ));
        }
        Ok(())
    }

    /// Claims and processes at most `max_in_flight` records. Claiming no more
    /// leases than can start immediately avoids a queue of already-expiring
    /// leases behind a slow broker publish.
    pub async fn pump_once(&self, now_epoch_ms: u64) -> Result<usize, AppError> {
        self.validate_config()?;
        self.storage
            .recover_expired_leases(now_epoch_ms)
            .await
            .map_err(|error| {
                AppError::persistence(format!("failed to recover expired outbox leases: {error}"))
            })?;

        let claim_limit = self.config.batch_size.min(self.config.max_in_flight);
        let records = self
            .storage
            .claim_batch(
                &self.config.worker_id,
                self.config.lease_duration_ms,
                claim_limit,
                None,
                now_epoch_ms,
            )
            .await
            .map_err(|error| {
                AppError::persistence(format!("failed to claim outbox batch: {error}"))
            })?;

        if records.is_empty() {
            return Ok(0);
        }

        let mut tasks = tokio::task::JoinSet::new();
        for record in records {
            tasks.spawn(process_record(
                Arc::clone(&self.storage),
                Arc::clone(&self.publisher),
                self.config.clone(),
                record,
                now_epoch_ms,
            ));
        }

        let mut processed = 0usize;
        let mut first_error = None;
        while let Some(joined) = tasks.join_next().await {
            match joined {
                Ok(Ok(())) => processed += 1,
                Ok(Err(error)) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
                Err(join_error) => {
                    if first_error.is_none() {
                        first_error = Some(AppError::internal(format!(
                            "relay task terminated unexpectedly: {join_error}"
                        )));
                    }
                }
            }
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        Ok(processed)
    }

    /// Stops the worker loop.
    pub fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

async fn publish_with_heartbeat<S, P>(
    storage: &S,
    publisher: &P,
    worker_id: &str,
    record_id: Uuid,
    lease_token: Uuid,
    lease_duration_ms: u64,
    heartbeat_interval_ms: u64,
    publisher_timeout_ms: u64,
    envelope: EventEnvelope,
    initial_now_epoch_ms: u64,
) -> Result<Result<(), PublishFailure>, String>
where
    S: OutboxStorage,
    P: EventPublisher,
{
    let started = tokio::time::Instant::now();
    let deadline = started + Duration::from_millis(publisher_timeout_ms);
    let mut heartbeat = tokio::time::interval(Duration::from_millis(heartbeat_interval_ms));
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    heartbeat.tick().await; // consume Tokio's immediate first tick
    let publish = publisher.publish_with_outcome(envelope);
    tokio::pin!(publish);

    loop {
        tokio::select! {
            outcome = &mut publish => return Ok(outcome),
            _ = heartbeat.tick() => {
                let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                let now = initial_now_epoch_ms.saturating_add(elapsed);
                storage.renew_lease_fenced(
                    record_id,
                    worker_id,
                    lease_token,
                    lease_duration_ms,
                    now,
                ).await.map_err(|error| format!("relay lease heartbeat failed: {error}"))?;
            }
            _ = tokio::time::sleep_until(deadline) => {
                return Err(format!(
                    "publisher deadline exceeded after {publisher_timeout_ms}ms; broker acceptance is unknown"
                ));
            }
        }
    }
}

async fn process_record<S, P>(
    storage: Arc<S>,
    publisher: Arc<P>,
    config: WorkerConfig,
    record: OutboxRecord,
    initial_now_epoch_ms: u64,
) -> Result<(), AppError>
where
    S: OutboxStorage + 'static,
    P: EventPublisher + 'static,
{
    let lease_token = record.lease_token.ok_or_else(|| {
        AppError::persistence(format!(
            "storage claimed outbox event {} without a lease token; refusing to publish",
            record.id
        ))
    })?;
    let tenant_id = match record.tenant_id.as_deref() {
        Some(value) => TenantId::parse(value)?,
        None => TenantId::system(),
    };
    let envelope = EventEnvelope {
        id: EventId(record.id),
        event_type: record.event_type.clone(),
        topic: record.topic.clone(),
        tenant_id,
        correlation_id: CorrelationId::new(),
        execution_id: ExecutionId::new(),
        timestamp: OffsetDateTime::now_utc(),
        payload: record.payload.clone(),
    };

    let attempt_started = tokio::time::Instant::now();
    let publish_result = publish_with_heartbeat(
        storage.as_ref(),
        publisher.as_ref(),
        &config.worker_id,
        record.id,
        lease_token,
        config.lease_duration_ms,
        config.heartbeat_interval_ms,
        config.publisher_timeout_ms,
        envelope,
        initial_now_epoch_ms,
    )
    .await;
    let transition_now = initial_now_epoch_ms
        .saturating_add(u64::try_from(attempt_started.elapsed().as_millis()).unwrap_or(u64::MAX));

    let publish_result = match publish_result {
        Ok(result) => result,
        Err(reason) => {
            storage.mark_indeterminate_fenced(
                record.id, &config.worker_id, lease_token, &reason, transition_now,
            ).await.map_err(|error| AppError::persistence(format!(
                "event {} became uncertain ({reason}) and Indeterminate could not be persisted: {error}",
                record.id
            )))?;
            tracing::warn!(event_id = %record.id, "relay publish parked as indeterminate after deadline or lease-heartbeat failure");
            return Ok(());
        }
    };

    match publish_result {
        Ok(()) => {
            storage.mark_published_fenced(record.id, &config.worker_id, lease_token, transition_now)
                .await
                .map_err(|error| {
                    if matches!(&error, OutboxStorageError::FencedWorker { .. }) {
                        tracing::warn!(event_id = %record.id, worker_id = %config.worker_id, "relay completion rejected by lease fencing");
                    }
                    AppError::persistence(format!(
                        "event {} was published but its acknowledgement could not be committed: {error}",
                        record.id
                    ))
                })?;
            tracing::debug!(event_id = %record.id, topic = %record.topic, "outbox event published and fenced acknowledgement committed");
        }
        Err(failure) => {
            if failure.kind == PublishFailureKind::UnknownOutcome {
                storage.mark_indeterminate_fenced(
                    record.id, &config.worker_id, lease_token, &failure.error.message, transition_now,
                ).await.map_err(|error| AppError::persistence(format!(
                    "event {} has unknown delivery outcome and could not be parked as Indeterminate: {error}",
                    record.id
                )))?;
                return Ok(());
            }

            let (failure_kind, retry_after_ms) = match failure.kind {
                PublishFailureKind::RetryableNotAccepted => (FailureKind::Retryable, None),
                PublishFailureKind::PermanentNotAccepted => (FailureKind::Permanent, None),
                PublishFailureKind::RateLimited { retry_after_ms } => {
                    (FailureKind::RateLimited, retry_after_ms)
                }
                PublishFailureKind::UnknownOutcome => unreachable!("handled above"),
            };
            if FailureClassifier::should_retry(
                &config.retry_policy,
                failure_kind,
                record.attempt_count,
            ) {
                let delay = retry_after_ms.unwrap_or_else(|| {
                    FailureClassifier::calculate_backoff(&config.retry_policy, record.attempt_count)
                });
                storage
                    .schedule_retry_fenced(
                        record.id,
                        &config.worker_id,
                        lease_token,
                        delay,
                        transition_now,
                    )
                    .await
                    .map_err(|error| {
                        AppError::persistence(format!(
                            "failed to schedule retry for event {}: {error}",
                            record.id
                        ))
                    })?;
            } else {
                storage
                    .mark_dead_letter_fenced(
                        record.id,
                        &config.worker_id,
                        lease_token,
                        transition_now,
                    )
                    .await
                    .map_err(|error| {
                        AppError::persistence(format!(
                            "failed to dead-letter event {}: {error}",
                            record.id
                        ))
                    })?;
            }
        }
    }
    Ok(())
}
