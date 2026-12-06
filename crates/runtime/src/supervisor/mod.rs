//! Task supervisor (L14 Gap A): owns spawned tasks, isolates panics, shuts down.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;
use tokio::task::JoinSet;

#[derive(Debug, Clone)]
pub struct RestartPolicy {
    pub max_restarts: u32,
    pub window: Duration,
    pub backoff: Duration,
}

impl Default for RestartPolicy {
    fn default() -> Self {
        Self { max_restarts: 3, window: Duration::from_secs(60), backoff: Duration::from_millis(50) }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct SupervisorReport {
    pub completed: Vec<String>,
    pub panicked: Vec<String>,
    pub restarted: Vec<String>,
    pub exhausted: Vec<String>,
}

type TaskFn = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

pub struct TaskSupervisor {
    policy: RestartPolicy,
    tasks: Vec<(String, TaskFn)>,
    shutdown: Arc<Notify>,
}

impl TaskSupervisor {
    pub fn new(policy: RestartPolicy) -> Self {
        Self { policy, tasks: Vec::new(), shutdown: Arc::new(Notify::new()) }
    }

    pub fn spawn<F, Fut>(&mut self, name: impl Into<String>, f: F)
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.tasks.push((name.into(), Arc::new(move || Box::pin(f()))));
    }

    pub fn shutdown_handle(&self) -> Arc<Notify> {
        Arc::clone(&self.shutdown)
    }

    pub fn shutdown(&self) {
        self.shutdown.notify_waiters();
    }

    /// Run each task once. A panic (inner spawn's JoinError) is isolated into
    /// `panicked` — never restarted, never crashing the supervisor.
    pub async fn run_until_idle(&mut self, idle: Duration) -> SupervisorReport {
        let mut report = SupervisorReport::default();
        let mut set: JoinSet<(String, bool)> = JoinSet::new();
        for (name, f) in &self.tasks {
            let name = name.clone();
            let task = f();
            set.spawn(async move {
                match tokio::spawn(task).await {
                    Ok(()) => (name, false),
                    Err(e) => (name, e.is_panic()),
                }
            });
        }
        let deadline = tokio::time::sleep(idle);
        let shutdown = self.shutdown.notified();
        tokio::pin!(deadline);
        tokio::pin!(shutdown);
        loop {
            tokio::select! {
                _ = &mut deadline => break,
                _ = &mut shutdown => break,
                joined = set.join_next() => match joined {
                    Some(Ok((name, false))) => report.completed.push(name),
                    Some(Ok((name, true))) => report.panicked.push(name),
                    Some(Err(_)) | None => break,
                },
            }
        }
        set.abort_all();
        report
    }
}
