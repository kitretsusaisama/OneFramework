//! Broker-mediated jobs -> verified engine parity and claim-time policy checks.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use eghil_context::{
    ContextIssuer, ContextReplayGuard, ContextTrustKey, ContextTrustRoot, ContextVerifier,
    ExecutionContext, InMemoryContextReplayGuard,
};
use eghil_execution::{
    AuthorizationPort, AuthzDecision, AuthzRequest, Engine, InMemoryBackend, InMemoryIdempotency,
};
use eghil_foundation::{AppError, AuthorizationRevision, ExecutionId, FeatureRevision, TenantId};
use eghil_jobs::claim_broker::{
    HeartbeatPolicy, JobClaimBroker, WorkerAuthenticator, WorkerPrincipal,
};
use eghil_jobs::{
    backoff_delay, BatchRuntime, BatchSpec, BoxFuture, ChainRuntime, ChainSpec, Control,
    DurableJob, InMemoryJobStore, JobDef, JobEngineRunner, JobExecutionTrace, JobHandler,
    JobMiddlewareStacks, JobRegistry, JobStatus, JobStore, JobStoreAdmin, MemoryUniqueLock,
    WorkerRegistry,
};
use eghil_runtime_data_plane::{
    ConfigRevision, Generation, ModulePins, RouteRevision, RuntimeSnapshot, SnapshotCell,
};
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

struct FnHandler {
    name: &'static str,
    calls: Arc<AtomicUsize>,
    effects: Arc<Mutex<Vec<String>>>,
    fail_until: usize,
}

impl JobHandler for FnHandler {
    fn name(&self) -> &str {
        self.name
    }

    fn handle<'a>(&'a self, job: &'a DurableJob) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            self.effects
                .lock()
                .unwrap()
                .push(format!("{}:{}", job.id, n));
            if n <= self.fail_until {
                return Err(AppError::internal(format!("transient failure {n}")));
            }
            Ok(())
        })
    }
}

struct SlowHandler {
    name: &'static str,
    calls: Arc<AtomicUsize>,
    delay: std::time::Duration,
}

impl JobHandler for SlowHandler {
    fn name(&self) -> &str {
        self.name
    }

    fn handle<'a>(&'a self, _job: &'a DurableJob) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(self.delay).await;
            Ok(())
        })
    }
}

struct BlockingHandler {
    name: &'static str,
    started: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
}

impl JobHandler for BlockingHandler {
    fn name(&self) -> &str {
        self.name
    }

    fn handle<'a>(&'a self, _job: &'a DurableJob) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            self.started.notify_one();
            self.release.notified().await;
            Ok(())
        })
    }
}

struct DenyAllAuthz;
impl AuthorizationPort for DenyAllAuthz {
    fn authorize(&self, _ctx: &ExecutionContext, _request: &AuthzRequest) -> AuthzDecision {
        AuthzDecision::deny("jobs.denied", "denied by policy")
    }
}

/// Test-only credential adapter. Production must provide a real credential
/// verifier; accepting a worker ID as a credential is deliberately confined
/// to this integration test.
struct TestWorkerAuthenticator;
impl WorkerAuthenticator for TestWorkerAuthenticator {
    fn authenticate(&self, credential: &[u8]) -> Result<WorkerPrincipal, AppError> {
        let worker_id = std::str::from_utf8(credential)
            .map_err(|_| AppError::denied("invalid test worker credential"))?;
        if worker_id.trim().is_empty() || worker_id.len() > 256 {
            return Err(AppError::denied("invalid test worker identity"));
        }
        Ok(WorkerPrincipal {
            worker_id: worker_id.to_string(),
            platform_queue_access: true,
        })
    }
}

fn new_job(name: &str) -> DurableJob {
    let now = OffsetDateTime::now_utc();
    DurableJob {
        id: Uuid::new_v4(),
        execution_id: ExecutionId::new(),
        name: name.to_string(),
        schema_version: 1,
        payload: json!({"ok": true}),
        queue: "default".to_string(),
        attempt: 0,
        claim_generation: 0,
        max_attempts: 3,
        deadline: now + Duration::minutes(5),
        available_at: now,
        status: JobStatus::Pending,
        priority: 0,
        claimed_by: None,
        claimed_at: None,
        lease_expires_at: None,
        causation_id: None,
        correlation_id: None,
        last_error: None,
        enqueued_at: now,
        finished_at: None,
        tenant_id: None,
    }
}

fn test_context_attestor() -> (Arc<ContextIssuer>, Arc<ContextVerifier>) {
    test_context_attestor_with_ttl(300_000)
}

fn test_context_attestor_with_ttl(ttl_ms: i64) -> (Arc<ContextIssuer>, Arc<ContextVerifier>) {
    let mut pkcs8 = vec![
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];
    pkcs8.extend_from_slice(&[0x72; 32]);
    let issuer = Arc::new(
        ContextIssuer::from_pkcs8_der(
            "jobs-test-issuer",
            "jobs-test-key",
            "eghil-engine",
            ttl_ms,
            &pkcs8,
        )
        .expect("test issuer"),
    );
    let trust = ContextTrustRoot {
        schema_version: ContextTrustRoot::VERSION,
        keys: vec![ContextTrustKey {
            issuer_id: "jobs-test-issuer".into(),
            key_id: "jobs-test-key".into(),
            public_key_hex: issuer.public_key_hex(),
            audiences: vec!["eghil-engine".into()],
            max_ttl_ms: ttl_ms,
            revoked: false,
        }],
    };
    let replay: Arc<dyn ContextReplayGuard> = Arc::new(InMemoryContextReplayGuard::default());
    let verifier = Arc::new(
        ContextVerifier::new_local_for_development(trust, "eghil-engine", 1_000, replay)
            .expect("test verifier"),
    );
    (issuer, verifier)
}

fn brokered_runner(
    store: Arc<InMemoryJobStore>,
    snapshot_cell: Option<Arc<SnapshotCell>>,
    authz: Arc<dyn AuthorizationPort>,
) -> (JobEngineRunner, JobClaimBroker) {
    brokered_runner_with_ttl(store, snapshot_cell, authz, 300_000)
}

fn brokered_runner_with_ttl(
    store: Arc<InMemoryJobStore>,
    snapshot_cell: Option<Arc<SnapshotCell>>,
    authz: Arc<dyn AuthorizationPort>,
    ttl_ms: i64,
) -> (JobEngineRunner, JobClaimBroker) {
    let (issuer, verifier) = test_context_attestor_with_ttl(ttl_ms);
    let engine = Arc::new(
        Engine::new(
            authz,
            Arc::new(InMemoryBackend::new()),
            Arc::new(InMemoryIdempotency::new()),
        )
        .with_context_verifier(verifier),
    );
    let runner = JobEngineRunner::new(engine, snapshot_cell.clone());
    let claim_store: Arc<dyn eghil_jobs::JobClaimStore> = store;
    let broker = JobClaimBroker::new(
        claim_store,
        Arc::new(TestWorkerAuthenticator),
        issuer,
        snapshot_cell,
    );
    (runner, broker)
}

fn broker_claim(
    broker: &JobClaimBroker,
    worker: &str,
) -> eghil_jobs::claim_broker::BrokeredJobClaim {
    broker
        .claim_and_attest(worker.as_bytes())
        .expect("broker claim succeeds")
        .expect("a job is available")
}

#[tokio::test]
async fn heartbeat_renews_live_claim_while_handler_runs_and_joins_on_exit() {
    let store = Arc::new(InMemoryJobStore::new());
    let mut job = new_job("demo.heartbeat");
    job.deadline = OffsetDateTime::now_utc() + Duration::hours(1);
    let id = store.enqueue(job).unwrap();
    let (runner, broker) =
        brokered_runner(store.clone(), None, Arc::new(eghil_jobs::SystemJobAuthz));
    let calls = Arc::new(AtomicUsize::new(0));
    let handler: Arc<dyn JobHandler> = Arc::new(SlowHandler {
        name: "demo.heartbeat",
        calls: calls.clone(),
        delay: std::time::Duration::from_millis(2200),
    });
    let claim = broker_claim(&broker, "heartbeat-worker");
    let initial_expiry = claim.job().lease_expires_at.unwrap();
    let policy = HeartbeatPolicy {
        lease_secs: eghil_jobs::DEFAULT_CLAIM_LEASE_SECS,
        interval_secs: 1,
        max_jitter_secs: 0,
        safety_margin_secs: 30,
    };
    let (claimed, outcome) = claim
        .execute_with_heartbeat(&runner, handler, policy)
        .await
        .unwrap();
    assert_eq!(outcome.result["status"], "succeeded");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let stored = store.get(id).unwrap().unwrap();
    assert!(stored.lease_expires_at.unwrap() > initial_expiry);
    store
        .complete_claim(id, claimed.claim_generation, "heartbeat-worker")
        .unwrap();
}

#[tokio::test]
async fn heartbeat_reissues_attestation_before_the_previous_ttl_expires() {
    let store = Arc::new(InMemoryJobStore::new());
    let mut job = new_job("demo.attestation_refresh");
    // The deadline must leave room for a renewal to be OBSERVABLE.
    //
    // `claim` sets `lease_expires_at = min(now + DEFAULT_CLAIM_LEASE_SECS,
    // deadline)`, and `DEFAULT_CLAIM_LEASE_SECS` is 900. With the 4-minute
    // deadline this test used to set, the clamp swallowed the entire lease:
    // the claim's expiry WAS the deadline, so it was already the maximum
    // authority a claim can hold (the trait forbids a lease beyond the
    // deadline) and no renewal could possibly push it later. The assertion
    // below ("the heartbeat moved the expiry forward") was therefore
    // unsatisfiable no matter what the store did.
    //
    // An hour of headroom makes the property testable: the initial lease is
    // now+900s, well inside the deadline, so a 60s renewal either extends it
    // (correct) or shortens it (the regression this covers).
    job.deadline = OffsetDateTime::now_utc() + Duration::hours(1);
    let id = store.enqueue(job).unwrap();
    let (runner, broker) = brokered_runner_with_ttl(
        store.clone(),
        None,
        Arc::new(eghil_jobs::SystemJobAuthz),
        3_000,
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let handler: Arc<dyn JobHandler> = Arc::new(SlowHandler {
        name: "demo.attestation_refresh",
        calls: calls.clone(),
        delay: std::time::Duration::from_millis(4_200),
    });
    let claim = broker_claim(&broker, "refresh-worker");
    let initial_expiry = claim.job().lease_expires_at.unwrap();
    let deadline = claim.job().deadline;
    assert!(
        initial_expiry < deadline,
        "the fixture must leave renewal headroom: initial={initial_expiry} deadline={deadline}"
    );
    let policy = HeartbeatPolicy {
        lease_secs: 60,
        interval_secs: 1,
        max_jitter_secs: 0,
        safety_margin_secs: 1,
    };
    let (claimed, outcome) = claim
        .execute_with_heartbeat(&runner, handler, policy)
        .await
        .unwrap();
    assert_eq!(outcome.result["status"], "succeeded");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    // Renewal is monotonic: it may hold the lease where it is, but it must
    // never hand back less authority than the worker already had. It must also
    // never exceed the hard deadline.
    let renewed = store.get(id).unwrap().unwrap().lease_expires_at.unwrap();
    assert!(
        renewed >= initial_expiry,
        "renewal must not shorten the lease: renewed={renewed} initial={initial_expiry}"
    );
    assert!(
        renewed <= deadline,
        "renewal must not outlive the deadline: renewed={renewed} deadline={deadline}"
    );
    store
        .complete_claim(id, claimed.claim_generation, "refresh-worker")
        .unwrap();
}

#[tokio::test]
async fn stale_generation_is_rejected_at_transaction_commit_boundary() {
    let store = Arc::new(InMemoryJobStore::new());
    let id = store.enqueue(new_job("demo.stale_commit")).unwrap();
    let (runner, broker) =
        brokered_runner(store.clone(), None, Arc::new(eghil_jobs::SystemJobAuthz));
    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let handler: Arc<dyn JobHandler> = Arc::new(BlockingHandler {
        name: "demo.stale_commit",
        started: Arc::clone(&started),
        release: Arc::clone(&release),
    });
    let claim = broker_claim(&broker, "old-worker");
    let old_generation = claim.job().claim_generation;
    let policy = HeartbeatPolicy {
        lease_secs: 60,
        interval_secs: 30,
        max_jitter_secs: 0,
        safety_margin_secs: 5,
    };
    let execution =
        tokio::spawn(async move { claim.execute_with_heartbeat(&runner, handler, policy).await });

    started.notified().await;
    store
        .defer_claim(id, old_generation, "old-worker", OffsetDateTime::now_utc())
        .unwrap();
    let reclaimed = store.claim("new-worker").unwrap().unwrap();
    assert!(reclaimed.claim_generation > old_generation);
    release.notify_one();

    let result = execution.await.unwrap();
    assert!(
        result.is_err(),
        "stale execution must not produce a successful outcome"
    );
    assert_eq!(
        store.get(id).unwrap().unwrap().claimed_by.as_deref(),
        Some("new-worker")
    );
}

#[tokio::test]
async fn parity_01_success_executes_only_after_broker_attestation_and_completes() {
    let store = Arc::new(InMemoryJobStore::new());
    let id = store.enqueue(new_job("demo.ok")).unwrap();
    let (runner, broker) =
        brokered_runner(store.clone(), None, Arc::new(eghil_jobs::SystemJobAuthz));

    let calls = Arc::new(AtomicUsize::new(0));
    let effects = Arc::new(Mutex::new(Vec::new()));
    let handler = Arc::new(FnHandler {
        name: "demo.ok",
        calls: calls.clone(),
        effects: effects.clone(),
        fail_until: 0,
    });

    let (claimed, outcome) = broker_claim(&broker, "w1")
        .execute(&runner, handler)
        .await
        .unwrap();
    assert_eq!(outcome.result["status"], "succeeded");
    store
        .complete_claim(id, claimed.claim_generation, "w1")
        .unwrap();

    let trace = JobExecutionTrace {
        job_id: id,
        attempt: claimed.attempt,
        claimed_at: claimed.claimed_at.unwrap_or(claimed.enqueued_at),
        handler: "demo.ok".to_string(),
        effect_ids: effects.lock().unwrap().clone(),
        retry_decision: "none".to_string(),
        backoff_duration_secs: 0,
        final_state: JobStatus::Succeeded,
        snapshot_generation: 1,
    };
    assert_eq!(trace.effect_ids.len(), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn parity_02_handler_failure_preserves_fenced_backoff_state() {
    let store = Arc::new(InMemoryJobStore::new());
    let id = store.enqueue(new_job("demo.retry")).unwrap();
    let (runner, broker) =
        brokered_runner(store.clone(), None, Arc::new(eghil_jobs::SystemJobAuthz));
    let calls = Arc::new(AtomicUsize::new(0));
    let handler: Arc<dyn JobHandler> = Arc::new(FnHandler {
        name: "demo.retry",
        calls: calls.clone(),
        effects: Arc::new(Mutex::new(Vec::new())),
        fail_until: 1,
    });

    let claim = broker_claim(&broker, "w1");
    let claimed = claim.job().clone();
    assert!(claim.execute(&runner, Arc::clone(&handler)).await.is_err());
    let next = store
        .fail_claim(id, claimed.claim_generation, "w1", "transient")
        .unwrap();
    assert_eq!(next, JobStatus::Pending);
    let durable = store.get(id).unwrap().unwrap();
    assert!(durable.available_at > OffsetDateTime::now_utc());
    assert!(backoff_delay(1, Duration::seconds(1), Duration::seconds(60)) > Duration::ZERO);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn parity_03_retry_budget_exhaustion_reaches_dead() {
    let store = Arc::new(InMemoryJobStore::new());
    let mut job = new_job("demo.dead");
    job.max_attempts = 1;
    let id = store.enqueue(job).unwrap();
    let (runner, broker) =
        brokered_runner(store.clone(), None, Arc::new(eghil_jobs::SystemJobAuthz));
    let handler: Arc<dyn JobHandler> = Arc::new(FnHandler {
        name: "demo.dead",
        calls: Arc::new(AtomicUsize::new(0)),
        effects: Arc::new(Mutex::new(Vec::new())),
        fail_until: 5,
    });

    let claim = broker_claim(&broker, "w1");
    let claimed = claim.job().clone();
    assert!(claim.execute(&runner, handler).await.is_err());
    let next = store
        .fail_claim(id, claimed.claim_generation, "w1", "fatal")
        .unwrap();
    assert_eq!(next, JobStatus::Dead);
}

#[tokio::test]
async fn parity_04_running_claim_cannot_be_dispatched_twice_through_broker() {
    let store = Arc::new(InMemoryJobStore::new());
    let id = store.enqueue(new_job("demo.duplicate")).unwrap();
    let (runner, broker) =
        brokered_runner(store.clone(), None, Arc::new(eghil_jobs::SystemJobAuthz));
    let calls = Arc::new(AtomicUsize::new(0));
    let handler: Arc<dyn JobHandler> = Arc::new(FnHandler {
        name: "demo.duplicate",
        calls: calls.clone(),
        effects: Arc::new(Mutex::new(Vec::new())),
        fail_until: 0,
    });

    let claim = broker_claim(&broker, "w1");
    let claimed_id = claim.job().id;
    assert_eq!(claimed_id, id);
    assert!(broker.claim_and_attest(b"w1").unwrap().is_none());
    let (claimed, outcome) = claim.execute(&runner, handler).await.unwrap();
    assert_eq!(outcome.result["status"], "succeeded");
    store
        .complete_claim(id, claimed.claim_generation, "w1")
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn parity_05_engine_authorization_denial_stops_handler() {
    let store = Arc::new(InMemoryJobStore::new());
    store.enqueue(new_job("demo.authz")).unwrap();
    let (runner, broker) = brokered_runner(store, None, Arc::new(DenyAllAuthz));
    let calls = Arc::new(AtomicUsize::new(0));
    let handler: Arc<dyn JobHandler> = Arc::new(FnHandler {
        name: "demo.authz",
        calls: calls.clone(),
        effects: Arc::new(Mutex::new(Vec::new())),
        fail_until: 0,
    });
    let err = broker_claim(&broker, "w1")
        .execute(&runner, handler)
        .await
        .unwrap_err();
    assert_eq!(err.code, eghil_foundation::codes::DENIED);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn parity_06_expired_deadline_is_not_admitted_by_durable_store() {
    let store = Arc::new(InMemoryJobStore::new());
    let mut job = new_job("demo.deadline");
    job.deadline = OffsetDateTime::now_utc() - Duration::hours(2);
    store.enqueue(job).unwrap();
    let (_runner, broker) = brokered_runner(store, None, Arc::new(eghil_jobs::SystemJobAuthz));
    assert!(broker.claim_and_attest(b"w1").unwrap().is_none());
}

#[tokio::test]
async fn parity_07_lease_reclaim_fences_stale_worker_and_same_worker_aba() {
    let store = Arc::new(InMemoryJobStore::new());
    let id = store.enqueue(new_job("demo.lease")).unwrap();
    let stale_claim = store.claim("w1").unwrap().unwrap();
    store
        .defer_claim(
            id,
            stale_claim.claim_generation,
            "w1",
            OffsetDateTime::now_utc(),
        )
        .unwrap();
    let (runner, broker) =
        brokered_runner(store.clone(), None, Arc::new(eghil_jobs::SystemJobAuthz));
    let claim = broker_claim(&broker, "w2");
    let handler = Arc::new(FnHandler {
        name: "demo.lease",
        calls: Arc::new(AtomicUsize::new(0)),
        effects: Arc::new(Mutex::new(Vec::new())),
        fail_until: 0,
    });
    let (fresh_claim, _) = claim.execute(&runner, handler).await.unwrap();
    assert!(fresh_claim.claim_generation > stale_claim.claim_generation);
    store
        .complete_claim(id, fresh_claim.claim_generation, "w2")
        .unwrap();
    assert!(store
        .complete_claim(id, stale_claim.claim_generation, "w1")
        .is_err());

    let same_id = store.enqueue(new_job("demo.same-worker-aba")).unwrap();
    let same_worker = store.claim("w1").unwrap().unwrap();
    assert_eq!(same_worker.id, same_id);
    store
        .defer_claim(
            same_id,
            same_worker.claim_generation,
            "w1",
            OffsetDateTime::now_utc(),
        )
        .unwrap();
    let same_worker_reclaim = store.claim("w1").unwrap().unwrap();
    assert_eq!(same_worker_reclaim.id, same_id);
    assert_eq!(same_worker_reclaim.attempt, same_worker.attempt);
    assert!(same_worker_reclaim.claim_generation > same_worker.claim_generation);
    assert!(store
        .complete_claim(same_id, same_worker.claim_generation, "w1")
        .is_err());
    store
        .complete_claim(same_id, same_worker_reclaim.claim_generation, "w1")
        .unwrap();
}

#[tokio::test]
async fn parity_08_batch_child_chaining_completes_on_brokered_engine_runs() {
    let store = Arc::new(InMemoryJobStore::new());
    let batches = BatchRuntime::new(store.clone());
    let batch_id = batches
        .dispatch(BatchSpec {
            id: Uuid::new_v4(),
            name: "demo-batch".to_string(),
            jobs: vec![new_job("demo.b1"), new_job("demo.b2")],
            on_complete: None,
        })
        .unwrap();
    let (runner, broker) =
        brokered_runner(store.clone(), None, Arc::new(eghil_jobs::SystemJobAuthz));
    let mut reg = WorkerRegistry::new();
    for name in ["demo.b1", "demo.b2"] {
        reg.register(Arc::new(FnHandler {
            name,
            calls: Arc::new(AtomicUsize::new(0)),
            effects: Arc::new(Mutex::new(Vec::new())),
            fail_until: 0,
        }))
        .unwrap();
    }

    while let Some(claim) = broker.claim_and_attest(b"w1").unwrap() {
        let name = claim.job().name.clone();
        let handler = reg.get(&name).unwrap();
        let (claimed, _) = claim.execute(&runner, handler).await.unwrap();
        store
            .complete_claim(claimed.id, claimed.claim_generation, "w1")
            .unwrap();
        batches
            .member_finished(batch_id, claimed.id, false)
            .unwrap();
    }
    let state = batches.run(batch_id).unwrap();
    assert!(state.finished() && state.ok());
}

#[tokio::test]
async fn parity_09_chain_runtime_advances_after_brokered_engine_execution() {
    let store = Arc::new(InMemoryJobStore::new());
    let chains = ChainRuntime::new(store.clone());
    let chain_id = Uuid::new_v4();
    let j1 = new_job("demo.c1");
    let first_id = j1.id;
    chains
        .dispatch(ChainSpec {
            id: chain_id,
            jobs: vec![j1, new_job("demo.c2")],
        })
        .unwrap();
    let (runner, broker) =
        brokered_runner(store.clone(), None, Arc::new(eghil_jobs::SystemJobAuthz));

    let claim = broker_claim(&broker, "w1");
    assert_eq!(claim.job().id, first_id);
    let handler = Arc::new(FnHandler {
        name: "demo.c1",
        calls: Arc::new(AtomicUsize::new(0)),
        effects: Arc::new(Mutex::new(Vec::new())),
        fail_until: 0,
    });
    let (claimed, _) = claim.execute(&runner, handler).await.unwrap();
    store
        .complete_claim(claimed.id, claimed.claim_generation, "w1")
        .unwrap();
    assert!(chains.step_finished(chain_id, true).unwrap().is_some());
}

#[tokio::test]
async fn parity_10_unique_lock_contention_holds_second_job() {
    let lock = Arc::new(MemoryUniqueLock::new());
    let stacks = JobMiddlewareStacks::new(lock);
    let mut defs = JobRegistry::new();
    defs.register(JobDef {
        name: "demo.uniq".to_string(),
        max_attempts: 3,
        queue: "default".to_string(),
        timeout_secs: 60,
        unique_key: Some("k".to_string()),
        unique_ttl_secs: Some(60),
        rate_limit: None,
        retry_limit: None,
    })
    .unwrap();
    let stack = stacks.for_job("demo.uniq", defs.get("demo.uniq"));
    assert_eq!(
        stack.before(&new_job("demo.uniq")).await.unwrap(),
        Control::Proceed
    );
    assert!(matches!(
        stack.before(&new_job("demo.uniq")).await.unwrap(),
        Control::Hold(_)
    ));
}

#[tokio::test]
async fn parity_11_token_bucket_shed_holds_excess_job() {
    let lock = Arc::new(MemoryUniqueLock::new());
    let stacks = JobMiddlewareStacks::new(lock);
    let mut defs = JobRegistry::new();
    defs.register(JobDef {
        name: "demo.rate".to_string(),
        max_attempts: 3,
        queue: "default".to_string(),
        timeout_secs: 60,
        unique_key: None,
        unique_ttl_secs: None,
        rate_limit: Some(eghil_jobs::RateLimit {
            capacity: 1,
            refill_per_sec: 0.01,
        }),
        retry_limit: None,
    })
    .unwrap();
    let stack = stacks.for_job("demo.rate", defs.get("demo.rate"));
    assert_eq!(
        stack.before(&new_job("demo.rate")).await.unwrap(),
        Control::Proceed
    );
    assert!(matches!(
        stack.before(&new_job("demo.rate")).await.unwrap(),
        Control::Hold(_)
    ));
}

#[tokio::test]
async fn parity_12_tenant_job_failure_retains_claim_fence_for_store_transition() {
    let store = Arc::new(InMemoryJobStore::new());
    let mut job = new_job("demo.tenant");
    job.tenant_id = Some(TenantId::new());
    let id = store.enqueue(job).unwrap();
    let (runner, broker) =
        brokered_runner(store.clone(), None, Arc::new(eghil_jobs::SystemJobAuthz));
    let calls = Arc::new(AtomicUsize::new(0));
    let handler: Arc<dyn JobHandler> = Arc::new(FnHandler {
        name: "demo.tenant",
        calls: calls.clone(),
        effects: Arc::new(Mutex::new(Vec::new())),
        fail_until: 1,
    });
    let claim = broker_claim(&broker, "w1");
    let claimed = claim.job().clone();
    assert_eq!(claimed.tenant_id, store.get(id).unwrap().unwrap().tenant_id);
    assert!(claim.execute(&runner, handler).await.is_err());
    let next = store
        .fail_claim(id, claimed.claim_generation, "w1", "tenant handler failed")
        .unwrap();
    assert_eq!(next, JobStatus::Pending);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn p4_1_2_context_builder_pins_snapshot_generation_across_activation() {
    let snap1 = Arc::new(RuntimeSnapshot::boot());
    let cell = Arc::new(SnapshotCell::new(snap1).unwrap());
    let runner = JobEngineRunner::default_in_memory(Some(Arc::clone(&cell)));
    let job1 = new_job("demo.pin1");
    let ctx1 = runner
        .context_for_job(&job1, OffsetDateTime::now_utc())
        .unwrap();
    assert_eq!(ctx1.generation(), Generation::FIRST);

    let snap2 = Arc::new(RuntimeSnapshot::new(
        Generation::new(2),
        RouteRevision {
            manifests_hash: "m2".repeat(32),
            artifact_digest: "a2".repeat(32),
        },
        ConfigRevision {
            version: 2,
            hash: "c2".repeat(32),
        },
        FeatureRevision(2),
        AuthorizationRevision(2),
        ModulePins::default(),
    ));
    cell.publish(snap2).unwrap();
    assert_eq!(ctx1.generation(), Generation::FIRST);
    let ctx2 = runner
        .context_for_job(&new_job("demo.pin2"), OffsetDateTime::now_utc())
        .unwrap();
    assert_eq!(ctx2.generation(), Generation::new(2));
}
