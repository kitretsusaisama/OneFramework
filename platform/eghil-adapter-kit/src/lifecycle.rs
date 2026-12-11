//! Standard adapter lifecycle contract and serialized lifecycle controller.
//!
//! Constructors must remain side-effect-free. Configuration validation is
//! local-only; provider/network work starts only after `start` is invoked.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use eghil_foundation::{futures::BoxFuture, AppError};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex as AsyncMutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdapterState {
    Constructed,
    Configured,
    Starting,
    Ready,
    Degraded,
    Draining,
    Drained,
    Failed,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthStatus {
    Healthy,
    Degraded,
    Unhealthy,
}

/// Sanitized readiness response; do not place endpoints, credentials or raw provider errors here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadinessReport {
    pub ready: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthReport {
    pub status: HealthStatus,
    #[serde(default)]
    pub dependency_status: std::collections::BTreeMap<String, HealthStatus>,
    #[serde(default)]
    pub reason_codes: Vec<String>,
    pub latency_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrainReport {
    /// Accepted work in flight at the instant drain began.
    pub in_flight_at_start: u64,
    /// Number of that accepted work completed before drain returned.
    pub completed: u64,
    pub timed_out: bool,
}

/// Explicit finite budgets for each lifecycle boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LifecycleDeadlines {
    pub start: Duration,
    pub readiness: Duration,
    pub health: Duration,
    pub drain: Duration,
    pub close: Duration,
}

impl LifecycleDeadlines {
    pub fn from_manifest(spec: &crate::manifest::LifecycleSpec) -> Result<Self, AppError> {
        let read = |value: Option<u64>, field: &str| {
            value
                .filter(|milliseconds| *milliseconds > 0)
                .map(Duration::from_millis)
                .ok_or_else(|| {
                    AppError::validation(format!("missing or invalid lifecycle.{field}"))
                })
        };
        Self::new(
            read(spec.start_timeout_ms, "start_timeout_ms")?,
            read(spec.readiness_timeout_ms, "readiness_timeout_ms")?,
            read(spec.health_timeout_ms, "health_timeout_ms")?,
            read(spec.drain_timeout_ms, "drain_timeout_ms")?,
            read(spec.close_timeout_ms, "close_timeout_ms")?,
        )
    }

    pub fn new(
        start: Duration,
        readiness: Duration,
        health: Duration,
        drain: Duration,
        close: Duration,
    ) -> Result<Self, AppError> {
        if [start, readiness, health, drain, close]
            .iter()
            .any(Duration::is_zero)
        {
            return Err(AppError::validation(
                "all adapter lifecycle deadlines must be non-zero",
            ));
        }
        Ok(Self {
            start,
            readiness,
            health,
            drain,
            close,
        })
    }
}

/// Provider implementation port. All I/O must occur in these explicit methods,
/// never in the adapter constructor or config validation.
pub trait AdapterLifecycle: Send + Sync {
    fn validate_config(&self) -> Result<(), AppError>;
    fn start(&self) -> BoxFuture<'_, Result<(), AppError>>;
    fn readiness(&self) -> BoxFuture<'_, Result<ReadinessReport, AppError>>;
    fn health(&self) -> BoxFuture<'_, Result<HealthReport, AppError>>;
    /// Stops accepting provider work and drains already accepted provider work.
    /// This method may be invoked again after cancellation/timeout while the
    /// controller remains `Draining` or `Failed`; implementations must resume
    /// an idempotent drain and must never reopen operation admission.
    fn drain(&self, timeout: Duration) -> BoxFuture<'_, Result<DrainReport, AppError>>;
    fn close(&self) -> BoxFuture<'_, Result<(), AppError>>;
}

#[derive(Debug, Clone, Copy)]
struct LifecycleRuntimeState {
    state: AdapterState,
    start_attempted: bool,
    drained: bool,
}

/// Serializes lifecycle transitions and guarantees every attempted start is
/// drained before close, including partial/failed starts.
pub struct AdapterLifecycleController {
    adapter: Arc<dyn AdapterLifecycle>,
    state: Mutex<LifecycleRuntimeState>,
    operation: AsyncMutex<()>,
    deadlines: LifecycleDeadlines,
}

impl AdapterLifecycleController {
    pub fn new(adapter: Arc<dyn AdapterLifecycle>, deadlines: LifecycleDeadlines) -> Self {
        Self {
            adapter,
            state: Mutex::new(LifecycleRuntimeState {
                state: AdapterState::Constructed,
                start_attempted: false,
                drained: false,
            }),
            operation: AsyncMutex::new(()),
            deadlines,
        }
    }

    fn state_lock(&self) -> MutexGuard<'_, LifecycleRuntimeState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn state(&self) -> AdapterState {
        self.state_lock().state
    }

    /// Returns the immutable deadlines used by this controller so a managed
    /// operation runtime can verify that it was built from the same manifest.
    pub fn deadlines(&self) -> LifecycleDeadlines {
        self.deadlines
    }

    /// Whether a start attempt allocated or may have allocated resources that
    /// must be drained before close. Exposed to the managed runtime so host
    /// shutdown cannot skip partial-start cleanup.
    pub fn requires_drain_before_close(&self) -> bool {
        let state = self.state_lock();
        state.start_attempted && !state.drained && state.state != AdapterState::Closed
    }

    /// Validates static configuration without performing network I/O.
    pub async fn configure(&self) -> Result<(), AppError> {
        let _operation = self.operation.lock().await;
        match self.state() {
            AdapterState::Configured => return Ok(()),
            AdapterState::Constructed => {}
            state => {
                return Err(AppError::conflict(format!(
                    "adapter cannot configure from state {state:?}"
                )))
            }
        }
        if let Err(error) = self.adapter.validate_config() {
            self.state_lock().state = AdapterState::Failed;
            return Err(error);
        }
        self.state_lock().state = AdapterState::Configured;
        Ok(())
    }

    pub async fn start(&self) -> Result<HealthReport, AppError> {
        let _operation = self.operation.lock().await;
        if self.state() != AdapterState::Configured {
            return Err(AppError::conflict(
                "adapter must be configured before start",
            ));
        }
        {
            let mut state = self.state_lock();
            state.state = AdapterState::Starting;
            // From this point the implementation may have allocated resources,
            // even when start later returns an error or times out.
            state.start_attempted = true;
        }
        match tokio::time::timeout(self.deadlines.start, self.adapter.start()).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                self.state_lock().state = AdapterState::Failed;
                return Err(error);
            }
            Err(_) => {
                self.state_lock().state = AdapterState::Failed;
                return Err(AppError::timeout());
            }
        }

        let readiness =
            match tokio::time::timeout(self.deadlines.readiness, self.adapter.readiness()).await {
                Ok(Ok(report)) => report,
                Ok(Err(error)) => {
                    self.state_lock().state = AdapterState::Degraded;
                    return Err(error);
                }
                Err(_) => {
                    self.state_lock().state = AdapterState::Degraded;
                    return Err(AppError::timeout());
                }
            };
        if !readiness.ready {
            self.state_lock().state = AdapterState::Degraded;
            return Err(AppError::external(
                "adapter",
                readiness
                    .reason_code
                    .unwrap_or_else(|| "adapter not ready".into()),
            ));
        }

        let health = match tokio::time::timeout(self.deadlines.health, self.adapter.health()).await
        {
            Ok(Ok(report)) => report,
            Ok(Err(error)) => {
                self.state_lock().state = AdapterState::Degraded;
                return Err(error);
            }
            Err(_) => {
                self.state_lock().state = AdapterState::Degraded;
                return Err(AppError::timeout());
            }
        };
        self.state_lock().state = match health.status {
            HealthStatus::Healthy => AdapterState::Ready,
            HealthStatus::Degraded | HealthStatus::Unhealthy => AdapterState::Degraded,
        };
        if health.status == HealthStatus::Unhealthy {
            return Err(AppError::external("adapter", "adapter health is unhealthy"));
        }
        Ok(health)
    }

    pub async fn health(&self) -> Result<HealthReport, AppError> {
        let _operation = self.operation.lock().await;
        if !matches!(self.state(), AdapterState::Ready | AdapterState::Degraded) {
            return Err(AppError::conflict(
                "adapter health is available only while started",
            ));
        }
        let result = tokio::time::timeout(self.deadlines.health, self.adapter.health()).await;
        let report = match result {
            Ok(Ok(report)) => report,
            Ok(Err(error)) => {
                self.state_lock().state = AdapterState::Degraded;
                return Err(error);
            }
            Err(_) => {
                self.state_lock().state = AdapterState::Degraded;
                return Err(AppError::timeout());
            }
        };
        self.state_lock().state = match report.status {
            HealthStatus::Healthy => AdapterState::Ready,
            HealthStatus::Degraded | HealthStatus::Unhealthy => AdapterState::Degraded,
        };
        Ok(report)
    }

    pub async fn drain(&self) -> Result<DrainReport, AppError> {
        let _operation = self.operation.lock().await;
        {
            let mut state = self.state_lock();
            if !state.start_attempted
                || state.drained
                || !matches!(
                    state.state,
                    AdapterState::Ready
                        | AdapterState::Degraded
                        | AdapterState::Failed
                        | AdapterState::Draining
                )
            {
                return Err(AppError::conflict(
                    "only an undrained, attempted start can enter drain",
                ));
            }
            state.state = AdapterState::Draining;
        }
        let report = match tokio::time::timeout(
            self.deadlines.drain,
            self.adapter.drain(self.deadlines.drain),
        )
        .await
        {
            Ok(Ok(report)) => report,
            Ok(Err(error)) => {
                self.state_lock().state = AdapterState::Failed;
                return Err(error);
            }
            Err(_) => {
                self.state_lock().state = AdapterState::Failed;
                return Err(AppError::timeout());
            }
        };
        if report.timed_out || report.completed < report.in_flight_at_start {
            self.state_lock().state = AdapterState::Failed;
            return Err(AppError::external(
                "adapter",
                "adapter drain did not complete all accepted in-flight work",
            ));
        }
        {
            let mut state = self.state_lock();
            state.drained = true;
            state.state = AdapterState::Drained;
        }
        Ok(report)
    }

    pub async fn close(&self) -> Result<(), AppError> {
        let _operation = self.operation.lock().await;
        {
            let state = self.state_lock();
            if state.state == AdapterState::Closed {
                return Ok(());
            }
            let safe_without_drain = !state.start_attempted
                && matches!(
                    state.state,
                    AdapterState::Constructed | AdapterState::Configured | AdapterState::Failed
                );
            if !safe_without_drain && !state.drained {
                return Err(AppError::conflict("adapter must be drained before close"));
            }
        }
        match tokio::time::timeout(self.deadlines.close, self.adapter.close()).await {
            Ok(Ok(())) => {
                self.state_lock().state = AdapterState::Closed;
                Ok(())
            }
            Ok(Err(error)) => {
                self.state_lock().state = AdapterState::Failed;
                Err(error)
            }
            Err(_) => {
                self.state_lock().state = AdapterState::Failed;
                Err(AppError::timeout())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct FakeAdapter {
        calls: AtomicUsize,
        start_fails: AtomicBool,
        drain_in_flight: u64,
    }

    impl AdapterLifecycle for FakeAdapter {
        fn validate_config(&self) -> Result<(), AppError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        fn start(&self) -> BoxFuture<'_, Result<(), AppError>> {
            let fail = self.start_fails.load(Ordering::SeqCst);
            Box::pin(async move {
                if fail {
                    Err(AppError::external("test", "start failed"))
                } else {
                    Ok(())
                }
            })
        }
        fn readiness(&self) -> BoxFuture<'_, Result<ReadinessReport, AppError>> {
            Box::pin(async {
                Ok(ReadinessReport {
                    ready: true,
                    reason_code: None,
                })
            })
        }
        fn health(&self) -> BoxFuture<'_, Result<HealthReport, AppError>> {
            Box::pin(async {
                Ok(HealthReport {
                    status: HealthStatus::Healthy,
                    dependency_status: Default::default(),
                    reason_codes: vec![],
                    latency_ms: Some(1),
                })
            })
        }
        fn drain(&self, _timeout: Duration) -> BoxFuture<'_, Result<DrainReport, AppError>> {
            let count = self.drain_in_flight;
            Box::pin(async move {
                Ok(DrainReport {
                    in_flight_at_start: count,
                    completed: count,
                    timed_out: false,
                })
            })
        }
        fn close(&self) -> BoxFuture<'_, Result<(), AppError>> {
            Box::pin(async { Ok(()) })
        }
    }

    fn deadlines() -> LifecycleDeadlines {
        LifecycleDeadlines::new(
            Duration::from_secs(2),
            Duration::from_secs(2),
            Duration::from_secs(2),
            Duration::from_secs(2),
            Duration::from_secs(2),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn enforces_configure_start_drain_close_order() {
        let adapter = Arc::new(FakeAdapter {
            calls: AtomicUsize::new(0),
            start_fails: AtomicBool::new(false),
            drain_in_flight: 3,
        });
        let controller = AdapterLifecycleController::new(adapter.clone(), deadlines());
        assert_eq!(controller.state(), AdapterState::Constructed);
        controller.configure().await.unwrap();
        assert_eq!(controller.state(), AdapterState::Configured);
        controller.start().await.unwrap();
        assert_eq!(controller.state(), AdapterState::Ready);
        assert!(controller.drain().await.is_ok());
        assert_eq!(controller.state(), AdapterState::Drained);
        controller.close().await.unwrap();
        assert_eq!(controller.state(), AdapterState::Closed);
    }

    #[tokio::test]
    async fn failed_partial_start_must_still_drain_before_close() {
        let adapter = Arc::new(FakeAdapter {
            calls: AtomicUsize::new(0),
            start_fails: AtomicBool::new(true),
            drain_in_flight: 2,
        });
        let controller = AdapterLifecycleController::new(adapter, deadlines());
        controller.configure().await.unwrap();
        assert!(controller.start().await.is_err());
        assert_eq!(controller.state(), AdapterState::Failed);
        assert!(controller.close().await.is_err());
        controller.drain().await.unwrap();
        controller.close().await.unwrap();
        assert_eq!(controller.state(), AdapterState::Closed);
    }

    #[tokio::test]
    async fn close_is_safe_before_any_start_attempt() {
        let adapter = Arc::new(FakeAdapter {
            calls: AtomicUsize::new(0),
            start_fails: AtomicBool::new(false),
            drain_in_flight: 0,
        });
        let controller = AdapterLifecycleController::new(adapter, deadlines());
        controller.close().await.unwrap();
        assert_eq!(controller.state(), AdapterState::Closed);
    }
}
