//! Distributed worker fleet coordination and monotonic lease fencing ($F_{k+1} > F_k$) (P14.4).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkerStatus {
    Active,
    Draining,
    Drained,
    Stopped,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum FleetError {
    #[error("Worker '{0}' not found")]
    WorkerNotFound(String),

    #[error("Worker '{0}' cannot claim tasks because it is in status {1:?}")]
    WorkerNotActive(String, WorkerStatus),

    #[error("Fencing violation on resource '{resource_id}': presented token {presented_token} is stale (active fencing epoch: {current_token})")]
    FencingViolation {
        resource_id: String,
        presented_token: u64,
        current_token: u64,
    },

    #[error("Lease on resource '{0}' has expired")]
    LeaseExpired(String),

    #[error("Resource '{0}' is already leased to another active worker '{1}'")]
    AlreadyLeased(String, String),
}

/// Strictly monotonically increasing fencing lease.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FencedLease {
    pub resource_id: String,
    pub worker_id: String,
    pub fencing_token: u64,
    pub acquired_at_epoch_ms: u64,
    pub expires_at_epoch_ms: u64,
}

struct WorkerInfo {
    status: WorkerStatus,
    in_flight_tasks: u32,
    last_heartbeat_epoch_ms: u64,
}

/// Thread-safe fleet coordinator enforcing monotonic fencing tokens and graceful draining.
#[derive(Default)]
pub struct WorkerFleetCoordinator {
    global_fencing_epoch: AtomicU64,
    workers: RwLock<HashMap<String, WorkerInfo>>,
    active_leases: RwLock<HashMap<String, FencedLease>>,
}

impl WorkerFleetCoordinator {
    pub fn new() -> Self {
        Self {
            global_fencing_epoch: AtomicU64::new(1),
            workers: RwLock::new(HashMap::new()),
            active_leases: RwLock::new(HashMap::new()),
        }
    }

    /// Registers a new worker in the active fleet.
    pub fn register_worker(&self, worker_id: impl Into<String>, now_epoch_ms: u64) {
        let mut workers = self.workers.write().unwrap();
        workers.insert(
            worker_id.into(),
            WorkerInfo {
                status: WorkerStatus::Active,
                in_flight_tasks: 0,
                last_heartbeat_epoch_ms: now_epoch_ms,
            },
        );
    }

    /// Initiates graceful drain on a worker. Worker cannot accept new work, but finishes in-flight work.
    pub fn drain_worker(&self, worker_id: &str) -> Result<WorkerStatus, FleetError> {
        let mut workers = self.workers.write().unwrap();
        let info = workers
            .get_mut(worker_id)
            .ok_or_else(|| FleetError::WorkerNotFound(worker_id.to_string()))?;

        if info.in_flight_tasks == 0 {
            info.status = WorkerStatus::Drained;
        } else {
            info.status = WorkerStatus::Draining;
        }
        Ok(info.status)
    }

    /// Records task completion by a worker, updating drain state if in-flight tasks reach zero.
    pub fn complete_task(&self, worker_id: &str) -> Result<WorkerStatus, FleetError> {
        let mut workers = self.workers.write().unwrap();
        let info = workers
            .get_mut(worker_id)
            .ok_or_else(|| FleetError::WorkerNotFound(worker_id.to_string()))?;

        if info.in_flight_tasks > 0 {
            info.in_flight_tasks -= 1;
        }
        if info.status == WorkerStatus::Draining && info.in_flight_tasks == 0 {
            info.status = WorkerStatus::Drained;
        }
        Ok(info.status)
    }

    /// Acquires or steals an expired lease, issuing a strictly monotonic fencing token ($F_{k+1} > F_k$).
    pub fn acquire_lease(
        &self,
        resource_id: &str,
        worker_id: &str,
        duration_ms: u64,
        now_epoch_ms: u64,
    ) -> Result<FencedLease, FleetError> {
        // 1. Verify worker status is Active
        {
            let workers = self.workers.read().unwrap();
            let info = workers
                .get(worker_id)
                .ok_or_else(|| FleetError::WorkerNotFound(worker_id.to_string()))?;

            if info.status != WorkerStatus::Active {
                return Err(FleetError::WorkerNotActive(
                    worker_id.to_string(),
                    info.status,
                ));
            }
        }

        // 2. Lock leases and verify or claim
        let mut leases = self.active_leases.write().unwrap();
        if let Some(existing) = leases.get(resource_id) {
            // Check if existing lease is unexpired and held by a different worker
            if existing.expires_at_epoch_ms > now_epoch_ms && existing.worker_id != worker_id {
                return Err(FleetError::AlreadyLeased(
                    resource_id.to_string(),
                    existing.worker_id.clone(),
                ));
            }
        }

        // Monotonically increment global epoch: F_{k+1} > F_k
        let fencing_token = self.global_fencing_epoch.fetch_add(1, Ordering::SeqCst);
        let lease = FencedLease {
            resource_id: resource_id.to_string(),
            worker_id: worker_id.to_string(),
            fencing_token,
            acquired_at_epoch_ms: now_epoch_ms,
            expires_at_epoch_ms: now_epoch_ms + duration_ms,
        };

        leases.insert(resource_id.to_string(), lease.clone());

        // Increment in-flight tasks for worker
        let mut workers = self.workers.write().unwrap();
        if let Some(info) = workers.get_mut(worker_id) {
            info.in_flight_tasks += 1;
        }

        Ok(lease)
    }

    /// Verifies lease fencing before allowing state commit.
    /// Rejects any stale worker presenting an older or superseded fencing token.
    pub fn verify_and_commit(
        &self,
        resource_id: &str,
        worker_id: &str,
        presented_token: u64,
        now_epoch_ms: u64,
    ) -> Result<(), FleetError> {
        let mut leases = self.active_leases.write().unwrap();
        let existing = leases
            .get(resource_id)
            .ok_or_else(|| FleetError::LeaseExpired(resource_id.to_string()))?;

        // Monotonic fencing check: token must match active lease
        if existing.fencing_token != presented_token {
            return Err(FleetError::FencingViolation {
                resource_id: resource_id.to_string(),
                presented_token,
                current_token: existing.fencing_token,
            });
        }

        // Verify lease has not expired
        if existing.expires_at_epoch_ms < now_epoch_ms {
            leases.remove(resource_id);
            return Err(FleetError::LeaseExpired(resource_id.to_string()));
        }

        // Verify worker ownership
        if existing.worker_id != worker_id {
            return Err(FleetError::FencingViolation {
                resource_id: resource_id.to_string(),
                presented_token,
                current_token: existing.fencing_token,
            });
        }

        // Commit successful, remove lease
        leases.remove(resource_id);

        // Decrement worker in-flight task
        let mut workers = self.workers.write().unwrap();
        if let Some(info) = workers.get_mut(worker_id) {
            if info.in_flight_tasks > 0 {
                info.in_flight_tasks -= 1;
            }
            if info.status == WorkerStatus::Draining && info.in_flight_tasks == 0 {
                info.status = WorkerStatus::Drained;
            }
        }

        Ok(())
    }

    /// Updates worker heartbeat timestamp.
    pub fn heartbeat(&self, worker_id: &str, now_epoch_ms: u64) -> Result<(), FleetError> {
        let mut workers = self.workers.write().unwrap();
        let info = workers
            .get_mut(worker_id)
            .ok_or_else(|| FleetError::WorkerNotFound(worker_id.to_string()))?;
        info.last_heartbeat_epoch_ms = now_epoch_ms;
        Ok(())
    }

    /// Fetches the status of a registered worker.
    pub fn worker_status(&self, worker_id: &str) -> Option<WorkerStatus> {
        let workers = self.workers.read().unwrap();
        workers.get(worker_id).map(|w| w.status)
    }
}
