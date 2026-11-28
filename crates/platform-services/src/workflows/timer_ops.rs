//! Bounded durable timer processing and workflow deadline enforcement (KF06 CONT-05-03-02-01).
//!
//! Timer event builders are deliberately side-effect-free. Durable side effects are limited to
//! `TimerStore::complete_claim`, which atomically consumes the exact timer claim, appends the
//! workflow event and enqueues the KF04 wake-up. If the client times out after the database may
//! have committed, the deterministic event ID makes a retry safe.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use thiserror::Error;
use tokio::task::JoinSet;
use uuid::Uuid;

use super::contracts::{
    validate_lease_ttl, validate_page_size, TimerClaimCompletion, TimerStore, WakeupReason,
    WorkerId, WorkflowDeadlineExpiryRecord, WorkflowDeadlineStore, WorkflowEventType,
    WorkflowPortError, WorkflowScope, WorkflowTimerClaim, WorkflowWakeup, MAX_EVENT_PAGE_SIZE,
    MAX_LEASE_TTL_MS,
};

pub type WorkflowTimerEventBuilderFuture =
    Pin<Box<dyn Future<Output = Result<TimerClaimCompletion, String>> + Send + 'static>>;

/// Builds the event payload for a timer claim. Implementations MUST be deterministic and
/// side-effect-free: network calls and domain mutations belong after the transactional wake-up.
pub trait WorkflowTimerEventBuilder: Send + Sync + 'static {
    fn build(&self, claim: WorkflowTimerClaim) -> WorkflowTimerEventBuilderFuture;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkflowTimerWorkerConfig {
    pub batch_size: usize,
    pub max_concurrency: usize,
    pub lease_ttl_ms: u64,
    pub heartbeat_interval_ms: u64,
    pub processing_deadline_ms: u64,
}

impl WorkflowTimerWorkerConfig {
    pub fn validate(&self) -> Result<(), WorkflowTimerWorkerError> {
        validate_page_size(self.batch_size)?;
        validate_lease_ttl(self.lease_ttl_ms)?;
        if self.max_concurrency == 0
            || self.max_concurrency > 128
            || self.max_concurrency > self.batch_size
            || self.heartbeat_interval_ms == 0
            || self.heartbeat_interval_ms >= self.lease_ttl_ms / 2
            || self.processing_deadline_ms == 0
            || self.processing_deadline_ms > 24 * 60 * 60 * 1_000
            || self.lease_ttl_ms > MAX_LEASE_TTL_MS
        {
            return Err(WorkflowTimerWorkerError::InvalidConfiguration);
        }
        Ok(())
    }
}

#[derive(Debug, Error)]
pub enum WorkflowTimerWorkerError {
    #[error(transparent)]
    Port(#[from] WorkflowPortError),
    #[error("timer worker configuration is outside supported bounds")]
    InvalidConfiguration,
    #[error("timer event builder failed: {0}")]
    EventBuilder(String),
    #[error("timer processing exceeded its configured deadline")]
    ProcessingDeadline,
    #[error("timer processing task failed: {0}")]
    Task(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkflowTimerWorkerReport {
    pub claimed: usize,
    pub completed: usize,
    pub lease_lost: usize,
    pub failed: usize,
}

/// Runs one bounded timer batch. A supervisor owns the recurring cadence and shutdown policy.
pub struct WorkflowTimerWorker<S: TimerStore + 'static> {
    store: Arc<S>,
    owner_id: WorkerId,
    config: WorkflowTimerWorkerConfig,
    event_builder: Arc<dyn WorkflowTimerEventBuilder>,
}

impl<S: TimerStore + 'static> WorkflowTimerWorker<S> {
    pub fn new(
        store: Arc<S>,
        owner_id: WorkerId,
        config: WorkflowTimerWorkerConfig,
    ) -> Result<Self, WorkflowTimerWorkerError> {
        Self::with_event_builder(
            store,
            owner_id,
            config,
            Arc::new(DefaultWorkflowTimerEventBuilder),
        )
    }

    pub fn with_event_builder(
        store: Arc<S>,
        owner_id: WorkerId,
        config: WorkflowTimerWorkerConfig,
        event_builder: Arc<dyn WorkflowTimerEventBuilder>,
    ) -> Result<Self, WorkflowTimerWorkerError> {
        config.validate()?;
        Ok(Self {
            store,
            owner_id,
            config,
            event_builder,
        })
    }

    pub async fn run_once(
        &self,
        scope: &WorkflowScope,
    ) -> Result<WorkflowTimerWorkerReport, WorkflowTimerWorkerError> {
        // Do not claim more timers than can start immediately. Otherwise the tail of a large
        // batch would spend its lease waiting in this process before its heartbeat even starts.
        let claim_limit = self.config.batch_size.min(self.config.max_concurrency);
        let claim_deadline =
            tokio::time::Instant::now() + Duration::from_millis(self.config.processing_deadline_ms);
        let claims = tokio::time::timeout_at(
            claim_deadline,
            self.store.claim_due(
                scope,
                self.owner_id.clone(),
                claim_limit,
                self.config.lease_ttl_ms,
            ),
        )
        .await
        .map_err(|_| WorkflowTimerWorkerError::ProcessingDeadline)??;
        let mut report = WorkflowTimerWorkerReport {
            claimed: claims.len(),
            ..Default::default()
        };
        let mut pending = claims.into_iter();
        let mut tasks = JoinSet::new();

        loop {
            while tasks.len() < self.config.max_concurrency {
                let Some(claim) = pending.next() else {
                    break;
                };
                let store = self.store.clone();
                let event_builder = self.event_builder.clone();
                let config = self.config;
                tasks.spawn(async move {
                    process_timer_claim(store, event_builder, config, claim).await
                });
            }
            let Some(joined) = tasks.join_next().await else {
                break;
            };
            match joined {
                Ok(Ok(())) => report.completed += 1,
                Ok(Err(WorkflowTimerWorkerError::Port(WorkflowPortError::LeaseLost))) => {
                    report.lease_lost += 1;
                }
                Ok(Err(_)) | Err(_) => report.failed += 1,
            }
        }
        Ok(report)
    }
}

async fn process_timer_claim<S: TimerStore + 'static>(
    store: Arc<S>,
    event_builder: Arc<dyn WorkflowTimerEventBuilder>,
    config: WorkflowTimerWorkerConfig,
    mut claim: WorkflowTimerClaim,
) -> Result<(), WorkflowTimerWorkerError> {
    let deadline =
        tokio::time::Instant::now() + Duration::from_millis(config.processing_deadline_ms);
    let mut heartbeat = tokio::time::interval(Duration::from_millis(config.heartbeat_interval_ms));
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // interval's first tick is immediate; the claim has just been acquired.
    heartbeat.tick().await;
    let mut build = event_builder.build(claim.clone());

    let mut completion = loop {
        tokio::select! {
            built = &mut build => {
                break built.map_err(WorkflowTimerWorkerError::EventBuilder)?;
            }
            _ = heartbeat.tick() => {
                // A stalled database must not suspend the processing deadline. A timeout here
                // is ambiguous, so do not attempt completion; the durable lease expires and a
                // later owner receives a newer fence generation.
                claim = tokio::time::timeout_at(
                    deadline,
                    store.renew_claim(claim, config.lease_ttl_ms),
                )
                .await
                .map_err(|_| WorkflowTimerWorkerError::ProcessingDeadline)??;
            }
            _ = tokio::time::sleep_until(deadline) => {
                return Err(WorkflowTimerWorkerError::ProcessingDeadline);
            }
        }
    };

    // The builder saw the original claim. Replace its lease snapshot with the most recently
    // renewed exact handle before committing; the database remains authoritative for liveness.
    completion.claim = claim;
    tokio::time::timeout_at(deadline, store.complete_claim(completion))
        .await
        .map_err(|_| WorkflowTimerWorkerError::ProcessingDeadline)??;
    Ok(())
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultWorkflowTimerEventBuilder;

impl WorkflowTimerEventBuilder for DefaultWorkflowTimerEventBuilder {
    fn build(&self, claim: WorkflowTimerClaim) -> WorkflowTimerEventBuilderFuture {
        Box::pin(async move {
            let (event_type, wakeup_reason) = if claim.timer.kind.as_str() == "event_wait.timeout" {
                ("workflow.event_wait.timed_out", "event.wait.timeout")
            } else {
                ("workflow.timer.fired", "timer.elapsed")
            };
            let event_id = deterministic_timer_event_id(&claim)?;
            let payload = serde_json::json!({
                "schema": "kelson.workflow.timer.v1",
                "timer_id": claim.timer.timer_id,
                "timer_kind": claim.timer.kind.as_str(),
                "run_generation": claim.timer.generation.get(),
                "due_at_epoch_ms": claim.timer.due_at_epoch_ms,
            });
            let wakeup = WorkflowWakeup {
                event_id,
                scope: claim.timer.scope.clone(),
                instance_id: claim.timer.instance_id,
                reason: WakeupReason::parse(wakeup_reason).map_err(|error| error.to_string())?,
                not_before_delay_ms: 0,
            };
            Ok(TimerClaimCompletion {
                claim,
                event_id,
                event_type: WorkflowEventType::parse(event_type)
                    .map_err(|error| error.to_string())?,
                event_payload: payload,
                wakeup,
            })
        })
    }
}

fn deterministic_timer_event_id(claim: &WorkflowTimerClaim) -> Result<Uuid, String> {
    let scope = serde_json::to_string(&claim.timer.scope).map_err(|error| error.to_string())?;
    let identity = format!(
        "kf06.timer.fired.v1|{}|{}|{}|{}",
        scope,
        claim.timer.instance_id.0,
        claim.timer.timer_id,
        claim.timer.generation.get(),
    );
    Ok(Uuid::new_v5(&Uuid::NAMESPACE_OID, identity.as_bytes()))
}

#[derive(Debug, Error)]
pub enum WorkflowDeadlineSweeperError {
    #[error(transparent)]
    Port(#[from] WorkflowPortError),
    #[error("deadline sweep limit is outside supported bounds")]
    InvalidLimit,
    #[error("deadline sweep runtime must be between one millisecond and five minutes")]
    InvalidDeadline,
    #[error("deadline sweep exceeded its configured processing deadline")]
    ProcessingDeadline,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkflowDeadlineSweepReport {
    pub expired: Vec<WorkflowDeadlineExpiryRecord>,
}

/// Database-clock workflow deadline sweeper. Expiry is independent of heartbeat and suspension:
/// pausing timers never extends the immutable definition's absolute workflow deadline.
pub const DEFAULT_DEADLINE_SWEEP_DEADLINE_MS: u64 = 30_000;

pub struct WorkflowDeadlineSweeper<S: WorkflowDeadlineStore> {
    store: Arc<S>,
    batch_size: usize,
    processing_deadline_ms: u64,
}

impl<S: WorkflowDeadlineStore> WorkflowDeadlineSweeper<S> {
    pub fn new(store: Arc<S>, batch_size: usize) -> Result<Self, WorkflowDeadlineSweeperError> {
        Self::new_with_deadline(store, batch_size, DEFAULT_DEADLINE_SWEEP_DEADLINE_MS)
    }

    pub fn new_with_deadline(
        store: Arc<S>,
        batch_size: usize,
        processing_deadline_ms: u64,
    ) -> Result<Self, WorkflowDeadlineSweeperError> {
        if batch_size == 0 || batch_size > MAX_EVENT_PAGE_SIZE {
            return Err(WorkflowDeadlineSweeperError::InvalidLimit);
        }
        if processing_deadline_ms == 0 || processing_deadline_ms > 5 * 60 * 1_000 {
            return Err(WorkflowDeadlineSweeperError::InvalidDeadline);
        }
        Ok(Self {
            store,
            batch_size,
            processing_deadline_ms,
        })
    }

    pub async fn run_once(
        &self,
        scope: &WorkflowScope,
    ) -> Result<WorkflowDeadlineSweepReport, WorkflowDeadlineSweeperError> {
        let deadline =
            tokio::time::Instant::now() + Duration::from_millis(self.processing_deadline_ms);
        let expired =
            tokio::time::timeout_at(deadline, self.store.expire_due(scope, self.batch_size))
                .await
                .map_err(|_| WorkflowDeadlineSweeperError::ProcessingDeadline)??;
        Ok(WorkflowDeadlineSweepReport { expired })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::contracts::{FenceGeneration, RunGeneration, TimerKind};

    fn sample_claim() -> WorkflowTimerClaim {
        WorkflowTimerClaim {
            timer: super::super::contracts::WorkflowTimer {
                scope: WorkflowScope::Platform,
                instance_id: super::super::contracts::WorkflowInstanceId(Uuid::new_v4()),
                timer_id: Uuid::new_v4(),
                due_at_epoch_ms: 10_000,
                generation: RunGeneration::new(1).unwrap(),
                kind: TimerKind::parse("retry.delay").unwrap(),
            },
            lease_id: Uuid::new_v4(),
            owner_id: WorkerId::parse("timer-worker-a").unwrap(),
            fence_generation: FenceGeneration::new(1).unwrap(),
            lease_expires_at_epoch_ms: 20_000,
        }
    }

    #[test]
    fn timer_event_identity_is_stable_for_the_same_claim() {
        let claim = sample_claim();
        assert_eq!(
            deterministic_timer_event_id(&claim),
            deterministic_timer_event_id(&claim)
        );
    }

    #[test]
    fn timer_event_identity_changes_with_timer_generation() {
        let mut first = sample_claim();
        let mut second = first.clone();
        second.timer.generation = RunGeneration::new(2).unwrap();
        assert_ne!(
            deterministic_timer_event_id(&first),
            deterministic_timer_event_id(&second)
        );
        first.timer.timer_id = Uuid::new_v4();
        assert_ne!(
            deterministic_timer_event_id(&first),
            deterministic_timer_event_id(&second)
        );
    }

    #[tokio::test]
    async fn default_timer_builder_emits_one_deterministic_scoped_event_and_wakeup() {
        let claim = sample_claim();
        let first = DefaultWorkflowTimerEventBuilder
            .build(claim.clone())
            .await
            .unwrap();
        let second = DefaultWorkflowTimerEventBuilder
            .build(claim.clone())
            .await
            .unwrap();
        assert_eq!(first.event_id, second.event_id);
        assert_eq!(first.event_type.as_str(), "workflow.timer.fired");
        assert_eq!(first.wakeup.reason.as_str(), "timer.elapsed");
        assert_eq!(first.wakeup.event_id, first.event_id);
        assert_eq!(first.wakeup.scope, claim.timer.scope);
        assert_eq!(first.wakeup.instance_id, claim.timer.instance_id);
        assert_eq!(first.claim.lease_id, claim.lease_id);
    }

    #[tokio::test]
    async fn timeout_timer_uses_event_wait_timeout_contract() {
        let mut claim = sample_claim();
        claim.timer.kind = TimerKind::parse("event_wait.timeout").unwrap();
        let completion = DefaultWorkflowTimerEventBuilder.build(claim).await.unwrap();
        assert_eq!(
            completion.event_type.as_str(),
            "workflow.event_wait.timed_out"
        );
        assert_eq!(completion.wakeup.reason.as_str(), "event.wait.timeout");
    }

    struct NoopDeadlineStore;

    impl WorkflowDeadlineStore for NoopDeadlineStore {
        fn expire_due<'a>(
            &'a self,
            _scope: &'a WorkflowScope,
            _limit: usize,
        ) -> super::super::contracts::WorkflowPortFuture<'a, Vec<WorkflowDeadlineExpiryRecord>>
        {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    #[test]
    fn deadline_sweeper_deadline_is_bounded() {
        let store = Arc::new(NoopDeadlineStore);
        assert_eq!(DEFAULT_DEADLINE_SWEEP_DEADLINE_MS, 30_000);
        assert!(WorkflowDeadlineSweeper::new_with_deadline(store.clone(), 10, 0).is_err());
        assert!(
            WorkflowDeadlineSweeper::new_with_deadline(store.clone(), 10, 5 * 60 * 1_000 + 1)
                .is_err()
        );
        assert!(WorkflowDeadlineSweeper::new_with_deadline(store, 10, 5_000).is_ok());
    }

    #[test]
    fn timer_worker_configuration_rejects_unbounded_or_unsafe_heartbeat() {
        let valid = WorkflowTimerWorkerConfig {
            batch_size: 16,
            max_concurrency: 4,
            lease_ttl_ms: 30_000,
            heartbeat_interval_ms: 5_000,
            processing_deadline_ms: 120_000,
        };
        assert!(valid.validate().is_ok());
        let invalid = WorkflowTimerWorkerConfig {
            heartbeat_interval_ms: 15_000,
            ..valid
        };
        assert!(invalid.validate().is_err());
        let oversized = WorkflowTimerWorkerConfig {
            batch_size: MAX_EVENT_PAGE_SIZE + 1,
            ..valid
        };
        assert!(oversized.validate().is_err());
    }
}
