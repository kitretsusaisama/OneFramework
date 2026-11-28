//! Reconciliation engine for resolving indeterminate external outcomes (P14.11).

use std::sync::Arc;
use uuid::Uuid;

use crate::events::outbox::{DeliveryStatus, OutboxRecord, OutboxStorage, OutboxStorageError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeResult {
    /// Remote external system confirms operation succeeded.
    ConfirmedSuccess,
    /// Remote external system confirms operation failed or was never received.
    ConfirmedFailure,
    /// Remote external system is still uncertain / timed out.
    StillIndeterminate,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ReconciliationError {
    #[error("Record '{0}' not found")]
    RecordNotFound(Uuid),

    #[error("Record '{0}' is not in Indeterminate state")]
    NotIndeterminate(Uuid),

    #[error("Storage update failed: {0}")]
    StorageFailed(String),
}

/// Engine that queries external systems to reconcile indeterminate delivery outcomes.
/// It depends on the storage port, not on a particular in-memory adapter.
pub struct IndeterminateReconciler {
    outbox: Arc<dyn OutboxStorage>,
}

impl IndeterminateReconciler {
    pub fn new<S>(outbox: Arc<S>) -> Self
    where
        S: OutboxStorage + 'static,
    {
        let outbox: Arc<dyn OutboxStorage> = outbox;
        Self { outbox }
    }

    /// Acquires expired indeterminate records for a reconciliation worker. This is
    /// distinct from delivery claiming: the records remain non-publishable until a
    /// probe establishes an outcome.
    pub async fn claim_indeterminate_batch(
        &self,
        worker_id: &str,
        lease_duration_ms: u64,
        limit: usize,
        tenant_id: Option<&str>,
        now_epoch_ms: u64,
    ) -> Result<Vec<OutboxRecord>, ReconciliationError> {
        self.outbox
            .claim_indeterminate_batch(worker_id, lease_duration_ms, limit, tenant_id, now_epoch_ms)
            .await
            .map_err(|error| ReconciliationError::StorageFailed(error.to_string()))
    }

    /// Reconciles using a caller-provided observation time. Durable adapters must
    /// ignore worker time for the final mutation and enforce lease liveness using DB time.
    pub async fn reconcile_record<P, Fut>(
        &self,
        record_id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        now_epoch_ms: u64,
        probe: P,
    ) -> Result<DeliveryStatus, ReconciliationError>
    where
        P: Fn(Uuid) -> Fut,
        Fut: std::future::Future<Output = ProbeResult>,
    {
        let record = self
            .outbox
            .get_record(record_id)
            .await
            .map_err(|err| match err {
                OutboxStorageError::NotFound(_) => ReconciliationError::RecordNotFound(record_id),
                other => ReconciliationError::StorageFailed(other.to_string()),
            })?;

        if record.delivery_status != DeliveryStatus::Indeterminate {
            return Err(ReconciliationError::NotIndeterminate(record_id));
        }

        // Query remote system via an idempotent, read-only probe. The probe itself
        // must not repeat the original side effect.
        let probe_result = probe(record_id).await;

        match probe_result {
            ProbeResult::ConfirmedSuccess => {
                self.outbox
                    .reconcile_indeterminate_fenced(
                        record_id,
                        worker_id,
                        lease_token,
                        DeliveryStatus::Published,
                        now_epoch_ms,
                    )
                    .await
                    .map_err(|e| ReconciliationError::StorageFailed(e.to_string()))?;
                Ok(DeliveryStatus::Published)
            }
            ProbeResult::ConfirmedFailure => {
                self.outbox
                    .reconcile_indeterminate_fenced(
                        record_id,
                        worker_id,
                        lease_token,
                        DeliveryStatus::Retrying,
                        now_epoch_ms,
                    )
                    .await
                    .map_err(|e| ReconciliationError::StorageFailed(e.to_string()))?;
                Ok(DeliveryStatus::Retrying)
            }
            ProbeResult::StillIndeterminate => Ok(DeliveryStatus::Indeterminate),
        }
    }
}
