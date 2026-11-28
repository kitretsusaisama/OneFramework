//! Concrete managed-runtime integration for the process-local memory blob store.
//!
//! This is a reference/test adapter. Its dedicated manifest declares volatile
//! process-local durability; it must not be substituted for the persistent
//! local-storage or S3 adapters.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use keel_adapter_kit::{
    AdapterExecutionError, AdapterLifecycle, AdapterLifecycleController,
    AdapterOperationRuntime, DrainReport, HealthReport, HealthStatus,
    LifecycleDeadlines, OperationFailure, ReadinessReport,
};
use keel_foundation::{futures::BoxFuture, AppError};
use tokio::time::Instant;

use super::blob_store::{BlobStore, InMemoryBlobStore};

const MANIFEST_TOML: &str = include_str!("../../../../adapters/keel-storage-memory/adapter.toml");
const OPERATION_ERROR: &str = "managed memory storage operation failed";

struct InMemoryBlobStoreLifecycle;

impl AdapterLifecycle for InMemoryBlobStoreLifecycle {
    fn validate_config(&self) -> Result<(), AppError> {
        // Purely local validation; constructing the adapter performs no I/O.
        Ok(())
    }

    fn start(&self) -> BoxFuture<'_, Result<(), AppError>> {
        Box::pin(async { Ok(()) })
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
        // AdapterOperationRuntime has already closed admission and waited for
        // all accepted operation leases before invoking provider drain.
        Box::pin(async {
            Ok(DrainReport {
                in_flight_at_start: 0,
                completed: 0,
                timed_out: false,
            })
        })
    }

    fn close(&self) -> BoxFuture<'_, Result<(), AppError>> {
        Box::pin(async { Ok(()) })
    }
}

/// A process-local blob store whose every public operation passes through the
/// validated KF12 managed runtime.
#[derive(Clone)]
pub struct ManagedInMemoryBlobStore {
    inner: Arc<InMemoryBlobStore>,
    runtime: AdapterOperationRuntime,
    max_object_bytes: u64,
    max_key_bytes: u64,
}

impl ManagedInMemoryBlobStore {
    /// Constructs the adapter without starting it or performing provider I/O.
    pub fn new() -> Result<Self, AppError> {
        let manifest = keel_adapter_kit::manifest::AdapterManifest::parse_toml(MANIFEST_TOML)?;
        let deadlines = LifecycleDeadlines::from_manifest(&manifest.lifecycle)?;
        let read_limit = |name: &str| -> Result<u64, AppError> {
            match manifest.limits.get(name) {
                Some(keel_adapter_kit::manifest::LimitValue::Int(value)) if *value > 0 => {
                    Ok(*value as u64)
                }
                _ => Err(AppError::validation("invalid managed memory storage limit")),
            }
        };
        let max_object_bytes = read_limit("max_object_bytes")?;
        let max_key_bytes = read_limit("max_key_bytes")?;
        let lifecycle = Arc::new(AdapterLifecycleController::new(
            Arc::new(InMemoryBlobStoreLifecycle),
            deadlines,
        ));
        let runtime = AdapterOperationRuntime::from_manifest(&manifest, lifecycle)
            .map_err(|_| AppError::validation("invalid managed memory storage adapter contract"))?;

        Ok(Self {
            inner: Arc::new(InMemoryBlobStore::new()),
            runtime,
            max_object_bytes,
            max_key_bytes,
        })
    }

    /// Returns a clone of this instance's long-lived runtime for registration
    /// with one `AdapterHostSupervisor`. The clone shares lifecycle, breaker,
    /// bulkhead and retry-budget state; it is not a new runtime instance.
    pub fn runtime_handle(&self) -> AdapterOperationRuntime {
        self.runtime.clone()
    }

    pub fn adapter_id(&self) -> &str {
        self.runtime.adapter_id()
    }
}

impl BlobStore for ManagedInMemoryBlobStore {
    fn put(
        &self,
        key: &str,
        data: Vec<u8>,
    ) -> impl Future<Output = Result<(), String>> + Send {
        let runtime = self.runtime.clone();
        let inner = Arc::clone(&self.inner);
        let key = key.to_owned();
        let data = Arc::new(data);
        let max_object_bytes = self.max_object_bytes;
        let max_key_bytes = self.max_key_bytes;
        async move {
            validate_key(&key, max_key_bytes)?;
            if data.len() as u64 > max_object_bytes {
                return Err("object exceeds configured size limit".to_owned());
            }
            runtime
                .execute(
                    "put",
                    None,
                    Instant::now() + Duration::from_secs(5),
                    move |_attempt| {
                        let inner = Arc::clone(&inner);
                        let key = key.clone();
                        let data = Arc::clone(&data);
                        async move {
                            inner
                                .put(&key, data.as_ref().clone())
                                .await
                                .map_err(|_| {
                                    OperationFailure::permanent(AppError::internal(
                                        "memory storage provider operation failed",
                                    ))
                                })?;
                            Ok(())
                        }
                    },
                )
                .await
                .map_err(map_execution_error)
        }
    }

    fn get(
        &self,
        key: &str,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, String>> + Send {
        let runtime = self.runtime.clone();
        let inner = Arc::clone(&self.inner);
        let key = key.to_owned();
        let max_key_bytes = self.max_key_bytes;
        async move {
            validate_key(&key, max_key_bytes)?;
            runtime
                .execute(
                    "get",
                    None,
                    Instant::now() + Duration::from_secs(5),
                    move |_attempt| {
                        let inner = Arc::clone(&inner);
                        let key = key.clone();
                        async move {
                            inner.get(&key).await.map_err(|_| {
                                OperationFailure::permanent(AppError::internal(
                                    "memory storage provider operation failed",
                                ))
                            })
                        }
                    },
                )
                .await
                .map_err(map_execution_error)
        }
    }

    fn delete(&self, key: &str) -> impl Future<Output = Result<bool, String>> + Send {
        let runtime = self.runtime.clone();
        let inner = Arc::clone(&self.inner);
        let key = key.to_owned();
        let max_key_bytes = self.max_key_bytes;
        async move {
            validate_key(&key, max_key_bytes)?;
            runtime
                .execute(
                    "delete",
                    None,
                    Instant::now() + Duration::from_secs(5),
                    move |_attempt| {
                        let inner = Arc::clone(&inner);
                        let key = key.clone();
                        async move {
                            inner.delete(&key).await.map_err(|_| {
                                OperationFailure::permanent(AppError::internal(
                                    "memory storage provider operation failed",
                                ))
                            })
                        }
                    },
                )
                .await
                .map_err(map_execution_error)
        }
    }
}

fn validate_key(key: &str, max_key_bytes: u64) -> Result<(), String> {
    if key.is_empty()
        || key.len() as u64 > max_key_bytes
        || key.bytes().any(|byte| byte.is_ascii_control())
    {
        return Err("invalid object key".to_owned());
    }
    Ok(())
}

fn map_execution_error(_error: AdapterExecutionError) -> String {
    // Do not stringify provider/AppError diagnostics across this legacy String
    // port. Callers receive one stable, non-sensitive failure category.
    OPERATION_ERROR.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::BlobStore;
    use keel_adapter_kit::{AdapterHostSupervisor, AdapterHostState};

    #[tokio::test]
    async fn managed_blob_store_rejects_invalid_keys_before_runtime_admission() {
        let store = ManagedInMemoryBlobStore::new().unwrap();
        assert!(store.get("").await.is_err());
        assert!(store.delete("bad\nkey").await.is_err());
    }

    #[tokio::test]
    async fn managed_blob_store_rejects_io_before_host_start() {
        let store = ManagedInMemoryBlobStore::new().unwrap();
        assert!(store.get("object-a").await.is_err());
        assert_eq!(store.runtime_handle().state(), keel_adapter_kit::lifecycle::AdapterState::Constructed);
    }

    #[tokio::test]
    async fn managed_blob_store_round_trip_runs_through_host_supervisor() {
        let store = ManagedInMemoryBlobStore::new().unwrap();
        let mut host = AdapterHostSupervisor::new();
        host.register(store.runtime_handle()).unwrap();
        host.start().await.unwrap();
        assert_eq!(host.state(), AdapterHostState::Running);

        store.put("report/one", vec![1, 2, 3]).await.unwrap();
        assert_eq!(store.get("report/one").await.unwrap(), Some(vec![1, 2, 3]));
        assert!(store.delete("report/one").await.unwrap());
        assert_eq!(store.get("report/one").await.unwrap(), None);

        let report = host.shutdown().await;
        assert_eq!(report.closed, 1);
        assert_eq!(report.failed, 0);
        assert!(store.get("report/one").await.is_err());
    }

    #[tokio::test]
    async fn cloned_handles_share_one_runtime_and_one_in_memory_store() {
        let store = ManagedInMemoryBlobStore::new().unwrap();
        let cloned = store.clone();
        let mut host = AdapterHostSupervisor::new();
        host.register(store.runtime_handle()).unwrap();
        host.start().await.unwrap();

        store.put("shared", vec![9]).await.unwrap();
        assert_eq!(cloned.get("shared").await.unwrap(), Some(vec![9]));
        assert_eq!(store.adapter_id(), "keel.storage.memory");
        assert_eq!(host.shutdown().await.failed, 0);
    }
}
