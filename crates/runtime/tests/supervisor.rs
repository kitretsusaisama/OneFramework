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
