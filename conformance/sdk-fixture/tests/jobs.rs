//! Queued work (ADR 0032 §1): the durable job definition, the queue ports and
//! the tenant-scoped claim, through the facade door; the testkit's queue fake
//! stands in for the transport, as it does for object storage.

use eghil_framework::axum::http::HeaderMap;
use eghil_framework::axum::routing::post;
use eghil_framework::axum::Router;
use eghil_framework::eghil_jobs::{
    build_from_def, BoxFuture, DurableJob, InMemoryJobStore, JobDef, JobHandler, JobStatus,
    JobStore, JobStoreAdmin, QueueSnapshot, TenantJobStore, WorkerRegistry,
};
use eghil_framework::eghil_scheduling::{ScheduleItem, ScheduleSpec};
use eghil_framework::serde_json::json;
use eghil_framework::time::{Duration, OffsetDateTime};
use eghil_framework::tokio;
use eghil_framework::uuid::Uuid;
use eghil_framework::{AppError, TenantId};
use eghil_testkit::{QueueFake, TestApp, TENANT_HEADER};
use std::sync::{Arc, Mutex};

fn epoch() -> OffsetDateTime {
    OffsetDateTime::UNIX_EPOCH
}

#[test]
fn a_job_walks_the_queue_to_a_terminal_state() {
    let store = InMemoryJobStore::new();
    let def = JobDef::new("reports.monthly");
    let job = build_from_def(&def, json!({"period": "2026-09"}), epoch());
    assert_eq!(job.name, "reports.monthly", "the definition names the job");
    assert_eq!(job.status, JobStatus::Pending, "a new job is pending");
    assert_eq!(job.max_attempts, def.max_attempts);
    assert_eq!(job.queue, def.queue);

    let id = store.enqueue(job).expect("the job is enqueued");
    let snap = store.snapshot().expect("a queue snapshot");
    assert_eq!(snap.pending, 1);
    assert_eq!(snap.oldest_pending, Some(epoch()), "age is measurable");

    let claimed = store
        .claim("worker-1")
        .expect("a claim")
        .expect("the pending job is claimable");
    assert_eq!(claimed.id, id);
    assert_eq!(claimed.status, JobStatus::Running);
    assert_eq!(claimed.claimed_by.as_deref(), Some("worker-1"));
    assert_eq!(claimed.attempt, 1, "the claim counts an attempt");

    // A second worker claims nothing: the job has an owner now.
    assert!(
        store.claim("worker-2").expect("a claim").is_none(),
        "one claim per job"
    );

    store.complete(id).expect("the job completes");
    assert_eq!(
        store.snapshot().expect("a snapshot"),
        QueueSnapshot {
            pending: 0,
            running: 0,
            dead: 0,
            succeeded: 1,
            oldest_pending: None,
        },
        "the queue facts follow the job"
    );
    assert_eq!(
        store
            .get(id)
            .expect("a read")
            .expect("the job is kept")
            .status,
        JobStatus::Succeeded
    );
    assert_eq!(
        store.list(Some(JobStatus::Succeeded), 10).expect("a list").len(),
        1
    );
}

#[test]
fn a_deferred_job_is_given_back_and_a_killed_one_is_not() {
    let store = InMemoryJobStore::new();
    let def = JobDef::new("reports.weekly");
    let id = store
        .enqueue(build_from_def(&def, json!({}), epoch()))
        .expect("enqueued");

    store.claim("worker-1").expect("claimed");
    // Admission Hold: the job returns to pending at `available_at` and stays
    // claimable — the attempt it just consumed is given back, not burned as a
    // failure.
    store
        .defer(id, epoch() + Duration::days(1))
        .expect("the job is deferred");
    let held = store.get(id).expect("a read").expect("still there");
    assert_eq!(held.status, JobStatus::Pending, "a deferred job waits");
    assert_eq!(held.attempt, 0, "a Hold gives the consumed attempt back");
    assert!(
        store.claim("worker-2").expect("a claim").is_some(),
        "a deferred job whose window has opened is claimable again"
    );

    // The same call with a window still ahead holds the job back: the store
    // honours `available_at` rather than merely recording it.
    store
        .defer(id, OffsetDateTime::now_utc() + Duration::days(1))
        .expect("the job is deferred into the future");
    assert!(
        store.claim("worker-3").expect("a claim").is_none(),
        "a job whose window has not opened is not given back"
    );

    // A terminal refusal, whatever the state: dead right now, with the reason.
    store.kill(id, "operator abort").expect("the job is killed");
    let dead = store.get(id).expect("a read").expect("still there");
    assert_eq!(dead.status, JobStatus::Dead);
    assert_eq!(dead.last_error.as_deref(), Some("operator abort"));

    // Manual retry puts a dead job back on the queue.
    store.requeue(id).expect("requeued");
    assert_eq!(
        store.get(id).expect("a read").expect("there").status,
        JobStatus::Pending
    );
    assert_eq!(store.purge_pending().expect("purged"), 1, "queue:clear");
    assert_eq!(store.snapshot().expect("a snapshot").pending, 0);
    assert!(
        store.get(id).expect("a read").is_none(),
        "queue:clear removes the row it clears"
    );

    // queue:forget removes a dead row and refuses anything else.
    let doomed = store
        .enqueue(build_from_def(&def, json!({}), epoch()))
        .expect("enqueued");
    store.kill(doomed, "operator abort").expect("the job is dead");
    assert!(store.delete_dead(doomed).expect("the dead row is deleted"));
    assert!(
        !store.delete_dead(doomed).expect("a second forget"),
        "false means the row was not dead to begin with"
    );
}

#[test]
fn a_tenant_claims_only_its_own_queue() {
    let store = InMemoryJobStore::new();
    let def = JobDef::new("exports.build");
    let acme = TenantId::new();
    let other = TenantId::new();

    let id = store
        .enqueue_for(acme, build_from_def(&def, json!({"for": "acme"}), epoch()))
        .expect("the tenant job is enqueued");
    assert_eq!(
        store
            .get(id)
            .expect("a read")
            .expect("the job")
            .tenant_id,
        Some(acme),
        "the enqueue stamps the scope"
    );

    // Another tenant's worker claims nothing from this queue.
    assert!(
        store
            .claim_for(other, "worker-other")
            .expect("a claim")
            .is_none(),
        "queues are tenant-scoped"
    );
    let claimed = store
        .claim_for(acme, "worker-acme")
        .expect("a claim")
        .expect("the owner's worker claims its own job");
    assert_eq!(claimed.id, id);
    store
        .complete_for(acme, id)
        .expect("the tenant scope completes its own job");

    // A job pre-stamped for a different tenant is refused at the port, not
    // silently re-stamped.
    let mismatched = DurableJob {
        tenant_id: Some(other),
        ..build_from_def(&def, json!({}), epoch())
    };
    assert!(
        store.enqueue_for(acme, mismatched).is_err(),
        "the enqueue tenant wins nothing over the payload's"
    );
    let not_pending = DurableJob {
        status: JobStatus::Running,
        ..build_from_def(&def, json!({}), epoch())
    };
    assert!(
        store.enqueue_for(acme, not_pending).is_err(),
        "a new job must be pending"
    );
}

/// The route pushes through the same port an application would: the fake
/// records what the request queued, and nothing runs.
#[eghil_framework::tokio::test]
async fn a_route_queues_work_the_testkit_can_read_back() {
    let queue = Arc::new(QueueFake::new());
    let push_queue = Arc::clone(&queue);
    let router = Router::new().route(
        "/export",
        post(move |headers: HeaderMap| {
            let queue = Arc::clone(&push_queue);
            async move {
                let raw = headers
                    .get(TENANT_HEADER)
                    .expect("the harness names the tenant")
                    .to_str()
                    .expect("utf8 tenant");
                let tenant = TenantId::from_uuid(Uuid::parse_str(raw).expect("uuid tenant"));
                queue.enqueue(build_from_def(
                    &JobDef::new("exports.build"),
                    json!({"tenant": tenant}),
                    epoch(),
                ));
                "queued"
            }
        }),
    );

    let app = TestApp::new(router).tenant(TenantId::new().to_string());
    app.post("/export").send().await.assert_status(200);
    app.post("/export").send().await.assert_status(200);

    let pushed = queue.assert_enqueued("exports.build");
    assert_eq!(pushed.status, JobStatus::Pending, "queued, not run");
    assert_eq!(queue.count("exports.build"), 2, "both requests queued");
    assert_eq!(queue.jobs_named("exports.build").len(), 2);
    assert!(queue.jobs_named("nothing.queued").is_empty());
}

/// The dispatch table is application surface: an app writes the handler, the
/// worker loop claims through the store and runs the body it resolves.
#[eghil_framework::tokio::test]
async fn a_registered_handler_runs_the_job_it_serves() {
    struct CloseDay {
        ran: Arc<Mutex<Vec<String>>>,
    }

    impl JobHandler for CloseDay {
        fn name(&self) -> &str {
            "billing.close-day"
        }

        fn handle<'a>(&'a self, job: &'a DurableJob) -> BoxFuture<'a, Result<(), AppError>> {
            self.ran.lock().unwrap().push(job.name.clone());
            Box::pin(async move { Ok(()) })
        }
    }

    let ran = Arc::new(Mutex::new(Vec::new()));
    let mut registry = WorkerRegistry::new();
    assert!(registry.is_empty(), "an empty table serves nothing");
    registry
        .register(Arc::new(CloseDay {
            ran: Arc::clone(&ran),
        }))
        .expect("the handler is registered");
    assert!(
        registry
            .register(Arc::new(CloseDay {
                ran: Arc::clone(&ran),
            }))
            .is_err(),
        "one name serves one handler"
    );
    assert_eq!(registry.names(), vec!["billing.close-day"]);
    assert!(registry.get("nothing.served").is_none());

    let store = InMemoryJobStore::new();
    let def = JobDef::new("billing.close-day");
    let id = store
        .enqueue(build_from_def(&def, json!({}), epoch()))
        .expect("enqueued");
    let claimed = store
        .claim("worker-1")
        .expect("a claim")
        .expect("work to do");
    let handler = registry.get(&claimed.name).expect("the serving handler");
    handler.handle(&claimed).await.expect("the body ran");
    store.complete(id).expect("the job completes");
    assert_eq!(
        store
            .get(id)
            .expect("a read")
            .expect("the row is there")
            .status,
        JobStatus::Succeeded,
        "the handler's success is the job's terminal state"
    );
    assert_eq!(
        ran.lock().unwrap().as_slice(),
        ["billing.close-day"],
        "the body ran once, with the claimed job"
    );
}

/// A schedule item is the facade's, the queue it fires into is the harness's:
/// the same durable job the worker would claim.
#[test]
fn a_fired_schedule_lands_on_the_queue_the_harness_reads() {
    let mut app = TestApp::new(Router::new())
        .with_fake_queue()
        .with_fake_scheduler();
    app.schedule(ScheduleItem {
        name: "nightly-close".into(),
        operation: "billing.close-day".into(),
        spec: ScheduleSpec::Interval { secs: 60 },
        enabled: true,
        ..Default::default()
    })
    .expect("the item registers");

    let fired = app.run_due_schedules().expect("a tick");
    assert_eq!(
        fired,
        vec!["nightly-close".to_string()],
        "an item that never fired is due"
    );
    app.queue().assert_pushed_count("billing.close-day", 1);
    assert_eq!(app.queue().count("billing.close-day"), 1);
    assert_eq!(
        app.queue()
            .assert_enqueued("billing.close-day")
            .status,
        JobStatus::Pending,
        "the fired item is queued work, not run work"
    );
}
