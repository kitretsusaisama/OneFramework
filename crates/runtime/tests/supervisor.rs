use runtime::supervisor::{RestartPolicy, TaskSupervisor};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
async fn a_panicking_task_is_isolated_and_not_restarted() {
    let attempts = Arc::new(AtomicU32::new(0));
    let mut sup = TaskSupervisor::new(RestartPolicy::default());
    let a = attempts.clone();
    sup.spawn("boom", move || {
        let a = a.clone();
        async move {
            a.fetch_add(1, Ordering::SeqCst);
            panic!("kaboom");
        }
    });
    let report = sup.run_until_idle(Duration::from_millis(200)).await;
    assert_eq!(attempts.load(Ordering::SeqCst), 1, "a panic is terminal: run once");
    assert_eq!(report.panicked, vec!["boom".to_string()]);
}

#[tokio::test]
async fn transient_failure_restarts_up_to_budget_then_exhausts() {
    let attempts = Arc::new(AtomicU32::new(0));
    let mut sup = TaskSupervisor::new(RestartPolicy {
        max_restarts: 2,
        window: Duration::from_secs(60),
        backoff: Duration::from_millis(1),
    });
    let a = attempts.clone();
    sup.spawn_fallible("flaky", move || {
        let a = a.clone();
        async move { a.fetch_add(1, Ordering::SeqCst); Err(()) }
    });
    let report = sup.run_fallible().await;
    assert_eq!(attempts.load(Ordering::SeqCst), 3, "1 initial + 2 restarts");
    assert_eq!(report.exhausted, vec!["flaky".to_string()]);
}

#[tokio::test]
async fn success_after_retry_is_completed() {
    let n = Arc::new(AtomicU32::new(0));
    let mut sup = TaskSupervisor::new(RestartPolicy { max_restarts: 3, window: Duration::from_secs(60), backoff: Duration::from_millis(1) });
    let n2 = n.clone();
    sup.spawn_fallible("eventually", move || {
        let n2 = n2.clone();
        async move {
            let k = n2.fetch_add(1, Ordering::SeqCst);
            if k < 1 { Err(()) } else { Ok(()) }  // fails once, then succeeds
        }
    });
    let report = sup.run_fallible().await;
    assert_eq!(report.completed, vec!["eventually".to_string()]);
}

#[tokio::test]
async fn shutdown_ends_a_long_run_promptly() {
    // run_until_idle would wait the full 30s idle; shutdown() must end it fast.
    let mut sup = TaskSupervisor::new(RestartPolicy::default());
    sup.spawn("forever", || async { std::future::pending::<()>().await });
    let sig = sup.shutdown_handle();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        sig.notify_waiters();
    });
    let report = tokio::time::timeout(
        Duration::from_millis(500),
        sup.run_until_idle(Duration::from_secs(30)),
    )
    .await
    .expect("supervisor stopped promptly on shutdown");
    assert!(report.completed.is_empty(), "the forever task never completes");
}
