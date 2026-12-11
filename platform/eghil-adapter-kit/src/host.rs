//! Host-side composition for long-lived managed adapter runtimes.
//!
//! The host owns startup ordering and reverse-order shutdown. Registration is
//! configuration-only; it must happen before `start`. A failed startup closes
//! the adapter whose start was attempted (partial allocation is possible) and
//! rolls back previously started adapters in reverse registration order.

use std::collections::BTreeSet;

use eghil_foundation::AppError;

use crate::runtime::AdapterOperationRuntime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterHostState {
    Configuring,
    Starting,
    Running,
    Stopping,
    Stopped,
    Failed,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AdapterHostShutdownReport {
    pub closed: usize,
    pub failed: usize,
}

/// Owns the configured adapter instances for one host process.
///
/// Store exactly one runtime per configured provider instance. Do not create a
/// runtime per request: the runtime's breaker, retry budget, bulkhead and
/// lifecycle admission state are intentionally shared by its clones.
pub struct AdapterHostSupervisor {
    adapters: Vec<AdapterOperationRuntime>,
    ids: BTreeSet<String>,
    state: AdapterHostState,
}

impl Default for AdapterHostSupervisor {
    fn default() -> Self {
        Self::new()
    }
}

impl AdapterHostSupervisor {
    pub fn new() -> Self {
        Self {
            adapters: Vec::new(),
            ids: BTreeSet::new(),
            state: AdapterHostState::Configuring,
        }
    }

    pub fn state(&self) -> AdapterHostState {
        self.state
    }

    pub fn registered_count(&self) -> usize {
        self.adapters.len()
    }

    /// Registers one already-constructed runtime. No lifecycle I/O is invoked.
    pub fn register(&mut self, runtime: AdapterOperationRuntime) -> Result<(), AppError> {
        if self.state != AdapterHostState::Configuring {
            return Err(AppError::conflict(
                "adapter registration is closed after host startup begins",
            ));
        }
        if runtime.state() != crate::lifecycle::AdapterState::Constructed {
            return Err(AppError::conflict(
                "only constructed adapter runtimes may be registered",
            ));
        }
        let id = runtime.adapter_id().to_owned();
        if !self.ids.insert(id) {
            return Err(AppError::conflict("duplicate adapter identity in host"));
        }
        self.adapters.push(runtime);
        Ok(())
    }

    /// Configures and starts adapters in registration order.
    ///
    /// On failure, the current adapter is also closed because its `start` may
    /// have partially allocated resources before returning an error. Previously
    /// started adapters are closed in reverse order. The returned error is
    /// intentionally generic; provider details must use a reviewed redaction
    /// path, not the host's public error.
    pub async fn start(&mut self) -> Result<(), AppError> {
        if self.state != AdapterHostState::Configuring {
            return Err(AppError::conflict("adapter host can only start once"));
        }
        if self.adapters.is_empty() {
            return Err(AppError::validation(
                "adapter host requires at least one registered adapter",
            ));
        }

        self.state = AdapterHostState::Starting;
        for index in 0..self.adapters.len() {
            let adapter = &self.adapters[index];
            if adapter.configure().await.is_err() || adapter.start().await.is_err() {
                self.rollback_through(index).await;
                self.state = AdapterHostState::Failed;
                return Err(AppError::internal(
                    "adapter host startup failed; inspect redacted lifecycle events",
                ));
            }
        }

        self.state = AdapterHostState::Running;
        Ok(())
    }

    /// Drains and closes every registered adapter in reverse startup order.
    /// Shutdown continues after an individual failure so one unhealthy
    /// provider cannot prevent unrelated provider resources from closing.
    /// Calling shutdown again retries adapters whose previous close failed.
    pub async fn shutdown(&mut self) -> AdapterHostShutdownReport {
        if self.state == AdapterHostState::Stopped {
            return AdapterHostShutdownReport::default();
        }

        self.state = AdapterHostState::Stopping;
        let mut report = AdapterHostShutdownReport::default();
        for adapter in self.adapters.iter().rev() {
            match adapter.close().await {
                Ok(()) => report.closed += 1,
                Err(_) => {
                    report.failed += 1;
                    tracing::error!(
                        adapter_id = %adapter.adapter_id(),
                        "adapter host shutdown failed; retry is permitted"
                    );
                }
            }
        }
        self.state = if report.failed == 0 {
            AdapterHostState::Stopped
        } else {
            AdapterHostState::Failed
        };
        report
    }

    async fn rollback_through(&self, last_index: usize) {
        for adapter in self.adapters[..=last_index].iter().rev() {
            if adapter.close().await.is_err() {
                tracing::error!(
                    adapter_id = %adapter.adapter_id(),
                    "adapter host startup rollback failed; shutdown retry is required"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::{
        AdapterLifecycle, AdapterLifecycleController, DrainReport, HealthReport, HealthStatus,
        LifecycleDeadlines, ReadinessReport,
    };
    use crate::manifest::AdapterManifest;
    use crate::runtime::AdapterOperationRuntime;
    use eghil_foundation::{futures::BoxFuture, AppError};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    struct FakeLifecycle {
        name: String,
        fail_start: bool,
        events: Arc<Mutex<Vec<String>>>,
    }

    impl FakeLifecycle {
        fn event(&self, event: &str) {
            self.events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(format!("{}:{event}", self.name));
        }
    }

    impl AdapterLifecycle for FakeLifecycle {
        fn validate_config(&self) -> Result<(), AppError> {
            self.event("configure");
            Ok(())
        }

        fn start(&self) -> BoxFuture<'_, Result<(), AppError>> {
            self.event("start");
            let fail = self.fail_start;
            Box::pin(async move {
                if fail {
                    Err(AppError::internal("test provider startup failure"))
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
                    reason_codes: Vec::new(),
                    latency_ms: Some(0),
                })
            })
        }

        fn drain(&self, _timeout: Duration) -> BoxFuture<'_, Result<DrainReport, AppError>> {
            self.event("drain");
            Box::pin(async {
                Ok(DrainReport {
                    in_flight_at_start: 0,
                    completed: 0,
                    timed_out: false,
                })
            })
        }

        fn close(&self) -> BoxFuture<'_, Result<(), AppError>> {
            self.event("close");
            Box::pin(async { Ok(()) })
        }
    }

    fn runtime(
        name: &str,
        fail_start: bool,
        events: Arc<Mutex<Vec<String>>>,
    ) -> AdapterOperationRuntime {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let raw = std::fs::read_to_string(root.join("adapters/eghil-storage-memory/adapter.toml"))
            .unwrap();
        let mut manifest = AdapterManifest::parse_toml(&raw).unwrap();
        manifest.adapter.id = name.to_owned();
        let deadlines = LifecycleDeadlines::from_manifest(&manifest.lifecycle).unwrap();
        let lifecycle = Arc::new(AdapterLifecycleController::new(
            Arc::new(FakeLifecycle {
                name: name.to_owned(),
                fail_start,
                events,
            }),
            deadlines,
        ));
        AdapterOperationRuntime::from_manifest(&manifest, lifecycle).unwrap()
    }

    #[tokio::test]
    async fn starts_in_registration_order_and_shuts_down_in_reverse_order() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut host = AdapterHostSupervisor::new();
        host.register(runtime("test.adapter.a", false, Arc::clone(&events)))
            .unwrap();
        host.register(runtime("test.adapter.b", false, Arc::clone(&events)))
            .unwrap();

        assert_eq!(host.registered_count(), 2);
        host.start().await.unwrap();
        assert_eq!(host.state(), AdapterHostState::Running);
        assert_eq!(
            host.shutdown().await,
            AdapterHostShutdownReport {
                closed: 2,
                failed: 0
            }
        );
        assert_eq!(host.state(), AdapterHostState::Stopped);

        let events = events.lock().unwrap().clone();
        let start_a = events
            .iter()
            .position(|event| event == "test.adapter.a:start")
            .unwrap();
        let start_b = events
            .iter()
            .position(|event| event == "test.adapter.b:start")
            .unwrap();
        let close_b = events
            .iter()
            .position(|event| event == "test.adapter.b:close")
            .unwrap();
        let close_a = events
            .iter()
            .position(|event| event == "test.adapter.a:close")
            .unwrap();
        assert!(start_a < start_b);
        assert!(close_b < close_a);
    }

    #[tokio::test]
    async fn failed_start_rolls_back_current_and_previously_started_adapters() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut host = AdapterHostSupervisor::new();
        host.register(runtime("test.adapter.a", false, Arc::clone(&events)))
            .unwrap();
        host.register(runtime("test.adapter.b", true, Arc::clone(&events)))
            .unwrap();

        assert!(host.start().await.is_err());
        assert_eq!(host.state(), AdapterHostState::Failed);
        let events = events.lock().unwrap().clone();
        let close_b = events
            .iter()
            .position(|event| event == "test.adapter.b:close")
            .unwrap();
        let close_a = events
            .iter()
            .position(|event| event == "test.adapter.a:close")
            .unwrap();
        assert!(close_b < close_a);
        assert!(events.contains(&"test.adapter.b:drain".to_owned()));
        assert!(events.contains(&"test.adapter.a:drain".to_owned()));
    }

    #[tokio::test]
    async fn duplicate_adapter_identity_is_rejected_before_startup() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut host = AdapterHostSupervisor::new();
        host.register(runtime("test.adapter.same", false, Arc::clone(&events)))
            .unwrap();
        assert!(host
            .register(runtime("test.adapter.same", false, Arc::clone(&events)))
            .is_err());
        assert_eq!(host.registered_count(), 1);
        assert_eq!(host.state(), AdapterHostState::Configuring);
    }
}
