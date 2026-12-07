//! Authenticated ingress for durable job claims.
//!
//! The broker is the intended trust boundary between worker credentials,
//! durable claim ownership and host-context signing. It deliberately accepts
//! opaque credentials rather than a caller-constructed `DurableJob`.

use std::sync::Arc;
use std::time::Duration as StdDuration;
use std::time::Instant;

use keel_context::{
    ContextIssuer, ExecutionContext, SignedExecutionContextV2, VerifiedExecutionContext,
};
use keel_execution::{Engine, ExecutionFence, ExecutionFenceFuture};
use keel_foundation::AppError;
use keel_runtime_data_plane::{RuntimeSnapshot, SnapshotCell};
use time::OffsetDateTime;

use crate::{
    engine_adapter::{job_execution_binding, JobEngineRunner, CLAIM_LEASE_ATTESTATION_SKEW_SECS},
    DurableJob, JobClaimStore,
};

/// Authenticated worker identity returned only by the broker's configured
/// authenticator. `platform_queue_access` is an authorization decision, not a
/// caller-supplied request flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerPrincipal {
    pub worker_id: String,
    pub platform_queue_access: bool,
}

/// Verifies opaque worker credentials and resolves the worker's effective
/// identity and queue permissions. Implementations must fail closed and must
/// not derive identity from untrusted request metadata.
pub trait WorkerAuthenticator: Send + Sync {
    fn authenticate(&self, credential: &[u8]) -> Result<WorkerPrincipal, AppError>;
}

/// A claim and its host attestation are returned as one broker-produced value.
/// Callers cannot ask the runner to sign an arbitrary job snapshot through
/// this API; the broker first obtains the claim directly from the store.
pub struct BrokeredJobClaim {
    job: DurableJob,
    signed_context: SignedExecutionContextV2,
    store: Arc<dyn JobClaimStore>,
    issuer: Arc<ContextIssuer>,
    context_template: Arc<ExecutionContext>,
    observer: Arc<dyn JobLeaseObserver>,
}

impl BrokeredJobClaim {
    pub fn job(&self) -> &DurableJob {
        &self.job
    }

    /// Execute the exact broker-attested claim. The signed context remains
    /// encapsulated and cannot be detached by the caller and paired with a
    /// different job. The durable job is returned only after execution so the
    /// caller can submit its original claim fence to the store.
    pub async fn execute(
        self,
        runner: &JobEngineRunner,
        handler: Arc<dyn crate::JobHandler>,
    ) -> Result<(DurableJob, keel_execution::OperationOutcome), AppError> {
        self.execute_with_heartbeat(runner, handler, HeartbeatPolicy::default())
            .await
    }

    /// Execute while renewing the exact durable claim. Renewal failure is
    /// fail-closed: the execution future is dropped and no successful outcome
    /// is returned to the caller. The caller must still use the original
    /// `(job_id, generation, owner)` fence for its terminal store mutation.
    ///
    /// Every heartbeat refreshes the broker-issued attestation against the
    /// renewed durable claim. The same live fence is checked again immediately
    /// before the engine-owned transaction commits.
    pub async fn execute_with_heartbeat(
        self,
        runner: &JobEngineRunner,
        handler: Arc<dyn crate::JobHandler>,
        policy: HeartbeatPolicy,
    ) -> Result<(DurableJob, keel_execution::OperationOutcome), AppError> {
        let policy_result = policy
            .validate()
            .and_then(|_| policy.validate_attestation_ttl(self.issuer.ttl_ms()));
        if let Err(policy_error) = policy_result {
            return match self.release_claim_fenced().await {
                Ok(()) => Err(policy_error),
                Err(_) => Err(AppError::internal("invalid heartbeat policy and fenced claim release failed; lease recovery is required")),
            };
        }
        let owner =
            self.job.claimed_by.clone().ok_or_else(|| {
                AppError::denied("brokered claim has no owner for heartbeat fencing")
            })?;
        let verified = match runner
            .verify_claimed_attestation(&self.job, self.signed_context.clone())
            .await
        {
            Ok(verified) => verified,
            Err(original_error) => {
                return match self.release_claim_fenced().await {
                    Ok(()) => Err(original_error),
                    Err(_) => Err(AppError::internal("initial claim verification failed and fenced release also failed; lease recovery is required")),
                };
            }
        };
        let fence = Arc::new(LeaseExecutionFence {
            store: Arc::clone(&self.store),
            issuer: Arc::clone(&self.issuer),
            engine: runner.engine_handle(),
            baseline_job: self.job.clone(),
            owner,
            context_template: Arc::clone(&self.context_template),
            policy,
            observer: Arc::clone(&self.observer),
        });
        let execution_fence: Arc<dyn ExecutionFence> = fence.clone();
        let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let heartbeat_fence = Arc::clone(&fence);
        let heartbeat_verified = verified.clone();
        let mut heartbeat = tokio::spawn(async move {
            heartbeat_loop(heartbeat_fence, heartbeat_verified, stop_rx).await
        });

        let result_job = self.job.clone();
        let execution = runner.run_claimed_verified(&self.job, handler, &verified, execution_fence);
        tokio::pin!(execution);
        tokio::select! {
            result = &mut execution => {
                let _ = stop_tx.send(true);
                match heartbeat.await {
                    Ok(Ok(())) => result.map(|outcome| (result_job, outcome)),
                    Ok(Err(error)) => Err(error),
                    Err(_) => Err(AppError::internal(
                        "job heartbeat task failed; claim outcome is not trusted"
                    )),
                }
            }
            heartbeat_result = &mut heartbeat => {
                match heartbeat_result {
                    Ok(Err(error)) => Err(error),
                    Ok(Ok(())) => Err(AppError::internal("job heartbeat stopped before handler completion")),
                    Err(_) => Err(AppError::internal("job heartbeat task failed; execution was cancelled")),
                }
            }
        }
    }

    async fn release_claim_fenced(&self) -> Result<(), AppError> {
        let owner = self
            .job
            .claimed_by
            .as_deref()
            .ok_or_else(|| AppError::denied("brokered claim has no owner for fenced release"))?
            .to_owned();
        let store = Arc::clone(&self.store);
        let job_id = self.job.id;
        let generation = self.job.claim_generation;
        tokio::task::spawn_blocking(move || {
            store.defer_claim(job_id, generation, &owner, OffsetDateTime::now_utc())
        })
        .await
        .map_err(|_| AppError::internal("fenced claim-release worker panicked"))??;
        Ok(())
    }
}

/// Bounded heartbeat configuration. `interval_secs + max_jitter_secs` must
/// leave the configured safety margin inside the requested lease duration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeartbeatPolicy {
    pub lease_secs: u64,
    pub interval_secs: u64,
    pub max_jitter_secs: u64,
    pub safety_margin_secs: u64,
}

impl Default for HeartbeatPolicy {
    fn default() -> Self {
        Self {
            lease_secs: crate::DEFAULT_CLAIM_LEASE_SECS,
            // The current System execution profile has a 60s hard budget.
            // Keep the heartbeat cadence comfortably inside that boundary.
            interval_secs: 15,
            max_jitter_secs: 5,
            safety_margin_secs: 10,
        }
    }
}

impl HeartbeatPolicy {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.lease_secs == 0
            || self.lease_secs > crate::MAX_CLAIM_LEASE_SECS
            || self.interval_secs == 0
            || self.safety_margin_secs == 0
            || self
                .interval_secs
                .saturating_add(self.max_jitter_secs)
                .saturating_add(self.safety_margin_secs)
                >= self.lease_secs
        {
            return Err(AppError::validation("invalid heartbeat policy: interval and jitter must fit within the lease safety budget"));
        }
        Ok(())
    }

    /// The signer caps every envelope at its configured TTL. Heartbeats must
    /// refresh with enough time for deterministic jitter and the safety margin.
    pub fn validate_attestation_ttl(&self, ttl_ms: i64) -> Result<(), AppError> {
        if ttl_ms <= 0 {
            return Err(AppError::validation(
                "context issuer has no usable attestation TTL",
            ));
        }
        let ttl_secs = u64::try_from(ttl_ms / 1_000).unwrap_or(0);
        if self
            .interval_secs
            .saturating_add(self.max_jitter_secs)
            .saturating_add(self.safety_margin_secs)
            >= ttl_secs
        {
            return Err(AppError::validation(
                "heartbeat interval and jitter exceed context attestation refresh budget",
            ));
        }
        Ok(())
    }
}

async fn heartbeat_loop(
    fence: Arc<LeaseExecutionFence>,
    verified: VerifiedExecutionContext,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> Result<(), AppError> {
    let mut tick = 0u64;
    loop {
        // Deterministic per-claim positive jitter spreads workers without
        // introducing an RNG dependency or allowing an unbounded delay.
        let bytes = fence.baseline_job.id.as_bytes();
        let seed = bytes.iter().fold(
            fence.baseline_job.claim_generation.wrapping_add(tick),
            |acc, byte| acc.rotate_left(5) ^ u64::from(*byte),
        );
        let jitter = if fence.policy.max_jitter_secs == 0 {
            0
        } else {
            seed % (fence.policy.max_jitter_secs + 1)
        };
        let delay = StdDuration::from_secs(fence.policy.interval_secs.saturating_add(jitter));
        tokio::select! {
            _ = tokio::time::sleep(delay) => {},
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() { return Ok(()); }
            }
        }
        if *stop.borrow() {
            return Ok(());
        }

        fence.ensure_live(&verified).await?;
        tick = tick.wrapping_add(1);
    }
}

/// Low-cardinality event vocabulary. Implementations should map these to
/// counters/histograms without attaching job IDs, tenant IDs or worker IDs as
/// labels, which would create cardinality and data-disclosure risks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobLeaseEvent {
    RenewalAttempt,
    RenewalSucceeded,
    RenewalFailed,
    AttestationSucceeded,
    AttestationFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobLeaseObservation {
    pub event: JobLeaseEvent,
    pub duration_micros: u64,
    pub lease_remaining_secs: Option<u64>,
}

pub trait JobLeaseObserver: Send + Sync {
    fn observe(&self, observation: JobLeaseObservation);
}

#[derive(Debug, Default)]
struct NoopJobLeaseObserver;

impl JobLeaseObserver for NoopJobLeaseObserver {
    fn observe(&self, _observation: JobLeaseObservation) {}
}

struct LeaseExecutionFence {
    store: Arc<dyn JobClaimStore>,
    issuer: Arc<ContextIssuer>,
    engine: Arc<Engine>,
    baseline_job: DurableJob,
    owner: String,
    context_template: Arc<ExecutionContext>,
    policy: HeartbeatPolicy,
    observer: Arc<dyn JobLeaseObserver>,
}

impl LeaseExecutionFence {
    async fn release_after_refresh_failure(&self) -> Result<(), AppError> {
        let store = Arc::clone(&self.store);
        let job_id = self.baseline_job.id;
        let generation = self.baseline_job.claim_generation;
        let owner = self.owner.clone();
        tokio::task::spawn_blocking(move || {
            store.defer_claim(job_id, generation, &owner, OffsetDateTime::now_utc())
        })
        .await
        .map_err(|_| AppError::internal("fenced claim-release worker panicked"))??;
        Ok(())
    }
}

impl ExecutionFence for LeaseExecutionFence {
    fn ensure_live<'a>(
        &'a self,
        current: &'a VerifiedExecutionContext,
    ) -> ExecutionFenceFuture<'a> {
        Box::pin(async move {
            let started = Instant::now();
            self.observer.observe(JobLeaseObservation {
                event: JobLeaseEvent::RenewalAttempt,
                duration_micros: 0,
                lease_remaining_secs: None,
            });

            let store = Arc::clone(&self.store);
            let baseline = self.baseline_job.clone();
            let owner = self.owner.clone();
            let generation = baseline.claim_generation;
            let lease_secs = self.policy.lease_secs;
            let id = baseline.id;
            let renewed = tokio::task::spawn_blocking(move || {
                let mut latest = store
                    .get(id)?
                    .ok_or_else(|| AppError::denied("durable job claim no longer exists"))?;
                let mut expected_compare = baseline.clone();
                let mut actual_compare = latest.clone();
                expected_compare.lease_expires_at = None;
                actual_compare.lease_expires_at = None;
                if latest.status != crate::JobStatus::Running
                    || latest.claim_generation != generation
                    || latest.claimed_by.as_deref() != Some(owner.as_str())
                    || serde_json::to_vec(&expected_compare).ok()
                        != serde_json::to_vec(&actual_compare).ok()
                {
                    return Err(AppError::denied(
                        "durable job claim fence or immutable snapshot changed",
                    ));
                }
                let expires_at = store.renew_claim(id, generation, &owner, lease_secs)?;
                latest.lease_expires_at = Some(expires_at);
                Ok::<_, AppError>(latest)
            })
            .await
            .map_err(|_| AppError::internal("job lease renewal worker panicked"))?;

            let renewed_job = match renewed {
                Ok(job) => job,
                Err(error) => {
                    self.observer.observe(JobLeaseObservation {
                        event: JobLeaseEvent::RenewalFailed,
                        duration_micros: started.elapsed().as_micros().min(u64::MAX as u128) as u64,
                        lease_remaining_secs: None,
                    });
                    return Err(error);
                }
            };
            let expiry = renewed_job.lease_expires_at.ok_or_else(|| {
                AppError::denied("job store renewal returned no durable lease expiry")
            })?;
            let now = OffsetDateTime::now_utc();
            let safe_until = now + time::Duration::seconds(self.policy.safety_margin_secs as i64);
            if expiry <= safe_until || expiry > self.baseline_job.deadline {
                self.observer.observe(JobLeaseObservation {
                    event: JobLeaseEvent::RenewalFailed,
                    duration_micros: started.elapsed().as_micros().min(u64::MAX as u128) as u64,
                    lease_remaining_secs: Some((expiry - now).whole_seconds().max(0) as u64),
                });
                return match self.release_after_refresh_failure().await {
                    Ok(()) => Err(AppError::denied("job lease renewal returned an unsafe expiry; claim was fenced-deferred")),
                    Err(_) => Err(AppError::internal("job lease renewal returned an unsafe expiry and fenced release failed; lease recovery is required")),
                };
            }
            self.observer.observe(JobLeaseObservation {
                event: JobLeaseEvent::RenewalSucceeded,
                duration_micros: started.elapsed().as_micros().min(u64::MAX as u128) as u64,
                lease_remaining_secs: Some((expiry - now).whole_seconds().max(0) as u64),
            });

            let binding = job_execution_binding(&renewed_job)?;
            let signed = self
                .issuer
                .sign_context_with_binding(&self.context_template, &binding)?;
            match self
                .engine
                .refresh_verified_context(current, signed, &binding)
                .await
            {
                Ok(()) => {
                    self.observer.observe(JobLeaseObservation {
                        event: JobLeaseEvent::AttestationSucceeded,
                        duration_micros: started.elapsed().as_micros().min(u64::MAX as u128) as u64,
                        lease_remaining_secs: Some(
                            (expiry - OffsetDateTime::now_utc()).whole_seconds().max(0) as u64,
                        ),
                    });
                    Ok(())
                }
                Err(error) => {
                    self.observer.observe(JobLeaseObservation {
                        event: JobLeaseEvent::AttestationFailed,
                        duration_micros: started.elapsed().as_micros().min(u64::MAX as u128) as u64,
                        lease_remaining_secs: Some(
                            (expiry - OffsetDateTime::now_utc()).whole_seconds().max(0) as u64,
                        ),
                    });
                    match self.release_after_refresh_failure().await {
                        Ok(()) => Err(error),
                        Err(_) => Err(AppError::internal("lease refresh attestation failed and fenced release failed; lease recovery is required")),
                    }
                }
            }
        })
    }
}

/// Trusted job claim ingress. Keep this object inside the worker host; do not
/// expose its issuer or store as request-facing state.
pub struct JobClaimBroker {
    store: Arc<dyn JobClaimStore>,
    authenticator: Arc<dyn WorkerAuthenticator>,
    issuer: Arc<ContextIssuer>,
    snapshot_cell: Option<Arc<SnapshotCell>>,
    observer: Arc<dyn JobLeaseObserver>,
}

impl JobClaimBroker {
    pub fn new(
        store: Arc<dyn JobClaimStore>,
        authenticator: Arc<dyn WorkerAuthenticator>,
        issuer: Arc<ContextIssuer>,
        snapshot_cell: Option<Arc<SnapshotCell>>,
    ) -> Self {
        Self {
            store,
            authenticator,
            issuer,
            snapshot_cell,
            observer: Arc::new(NoopJobLeaseObserver),
        }
    }

    /// Attach a low-cardinality observer for lease/attestation lifecycle data.
    pub fn with_observer(mut self, observer: Arc<dyn JobLeaseObserver>) -> Self {
        self.observer = observer;
        self
    }

    /// Authenticate, claim, validate claim ownership and attest the exact
    /// store-returned snapshot. A platform queue credential is required
    /// because `JobStore::claim` is intentionally cross-tenant; tenant-only
    /// workers must use a future tenant-scoped broker port instead.
    pub fn claim_and_attest(
        &self,
        credential: &[u8],
    ) -> Result<Option<BrokeredJobClaim>, AppError> {
        if credential.is_empty() || credential.len() > 16 * 1024 {
            return Err(AppError::denied("invalid worker credential"));
        }
        let principal = self.authenticator.authenticate(credential)?;
        if principal.worker_id.trim().is_empty()
            || principal.worker_id.len() > 256
            || principal.worker_id.chars().any(char::is_control)
            || !principal.platform_queue_access
        {
            return Err(AppError::denied(
                "worker is not authorized for the platform job queue",
            ));
        }

        let job = match self.store.claim(&principal.worker_id)? {
            Some(job) => job,
            None => return Ok(None),
        };

        // Every operation after a successful durable claim is fallible. If
        // attestation cannot be completed, release only this exact claim using
        // its monotonic generation + owner fence. Never use an ID-only defer.
        match self.attest_claim(&principal.worker_id, job.clone()) {
            Ok((signed_context, context_template)) => Ok(Some(BrokeredJobClaim {
                job,
                signed_context,
                store: Arc::clone(&self.store),
                issuer: Arc::clone(&self.issuer),
                context_template,
                observer: Arc::clone(&self.observer),
            })),
            Err(original_error) => {
                let compensation = self.release_failed_attestation(&job, &principal.worker_id);
                match compensation {
                    Ok(()) => Err(original_error),
                    Err(_) => Err(AppError::internal(
                        "job claim attestation failed and fenced claim release also failed; lease recovery is required",
                    )),
                }
            }
        }
    }

    fn attest_claim(
        &self,
        worker_id: &str,
        job: DurableJob,
    ) -> Result<(SignedExecutionContextV2, Arc<ExecutionContext>), AppError> {
        job.claimed_at.ok_or_else(|| {
            AppError::denied("job store returned a claim without a claim timestamp")
        })?;
        let now = OffsetDateTime::now_utc();
        let lease_expires_at = job.lease_expires_at.ok_or_else(|| {
            AppError::denied("job store returned a claim without a persisted lease expiry")
        })?;
        let safe_lease_deadline =
            lease_expires_at - time::Duration::seconds(CLAIM_LEASE_ATTESTATION_SKEW_SECS as i64);
        if job.claimed_by.as_deref() != Some(worker_id)
            || job.claim_generation == 0
            || job.status != crate::JobStatus::Running
            || safe_lease_deadline <= now
        {
            return Err(AppError::denied(
                "job store returned an invalid, expired or unauthenticated claim",
            ));
        }

        let snapshot = self
            .snapshot_cell
            .as_ref()
            .map(|cell| cell.pin_guard())
            .unwrap_or_else(|| Arc::new(RuntimeSnapshot::boot()));
        let runner = JobEngineRunner::default_in_memory(self.snapshot_cell.clone());
        let context = runner.context_for_job_with_snapshot(&job, now, snapshot)?;
        let binding = job_execution_binding(&job)?;
        let signed = self.issuer.sign_context_with_binding(&context, &binding)?;
        Ok((signed, context))
    }

    /// Attest a claim the caller already owns.
    ///
    /// The ordinary ingress is [`JobClaimBroker::claim_and_attest`], which
    /// claims *and* attests in one step and is the right choice for a runner
    /// whose store it controls. A host that manages its own claim lifecycle
    /// (the worker dispatches through its own `JobStore` and needs admission,
    /// migration and middleware between claim and run) calls this instead: the
    /// claim must already be `Running`, owned by `worker_id`, unexpired, and
    /// carry its persisted lease. Anything else is refused — a caller must not
    /// be able to sign a snapshot it merely fabricated.
    ///
    /// On refusal nothing is mutated. On success the store is untouched: the
    /// caller keeps its claim fence and remains responsible for the terminal
    /// `complete_claim`/`fail_claim` (or the broker's own
    /// [`BrokeredJobClaim`] heartbeat, which renews the exact fence).
    pub fn attest_owned_claim(
        &self,
        credential: &[u8],
        job: &DurableJob,
    ) -> Result<BrokeredJobClaim, AppError> {
        if credential.is_empty() || credential.len() > 16 * 1024 {
            return Err(AppError::denied("invalid worker credential"));
        }
        let principal = self.authenticator.authenticate(credential)?;
        if principal.worker_id.trim().is_empty()
            || principal.worker_id.len() > 256
            || principal.worker_id.chars().any(char::is_control)
            || !principal.platform_queue_access
        {
            return Err(AppError::denied(
                "worker is not authorized for the platform job queue",
            ));
        }
        // `attest_claim` re-checks owner, generation, status and lease expiry;
        // this call adds no weaker path, it only skips the store's `claim`.
        let (signed_context, context_template) =
            self.attest_claim(&principal.worker_id, job.clone())?;
        Ok(BrokeredJobClaim {
            job: job.clone(),
            signed_context,
            store: Arc::clone(&self.store),
            issuer: Arc::clone(&self.issuer),
            context_template,
            observer: Arc::clone(&self.observer),
        })
    }

    fn release_failed_attestation(
        &self,
        job: &DurableJob,
        worker_id: &str,
    ) -> Result<(), AppError> {
        if job.claimed_by.as_deref() != Some(worker_id) || job.claim_generation == 0 {
            return Err(AppError::denied(
                "claim ownership cannot be proven for compensation",
            ));
        }
        self.store.defer_claim(
            job.id,
            job.claim_generation,
            worker_id,
            OffsetDateTime::now_utc(),
        )
    }
}

#[cfg(test)]
mod heartbeat_policy_tests {
    use super::*;

    #[test]
    fn default_heartbeat_policy_is_bounded() {
        assert!(HeartbeatPolicy::default().validate().is_ok());
    }

    #[test]
    fn rejects_interval_that_can_cross_lease_safety_budget() {
        let policy = HeartbeatPolicy {
            lease_secs: 60,
            interval_secs: 40,
            max_jitter_secs: 15,
            safety_margin_secs: 10,
        };
        assert!(policy.validate().is_err());
    }

    #[test]
    fn rejects_lease_above_store_maximum() {
        let policy = HeartbeatPolicy {
            lease_secs: crate::MAX_CLAIM_LEASE_SECS + 1,
            ..HeartbeatPolicy::default()
        };
        assert!(policy.validate().is_err());
    }
}
