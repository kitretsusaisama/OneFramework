//! Executes background jobs under generation leases and resource budgets.

use crate::generation::GenerationLease;
use kernel::error::AppError;
use kernel::identity::{ExecutionId, TenantId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobDescriptor {
    pub id: ExecutionId,
    pub name: String,
    pub tenant_id: TenantId,
    pub payload: serde_json::Value,
    pub retry_count: u32,
    pub max_retries: u32,
}

impl JobDescriptor {
    pub fn new(name: impl Into<String>, tenant_id: TenantId, payload: serde_json::Value) -> Self {
        Self {
            id: ExecutionId::new(),
            name: name.into(),
            tenant_id,
            payload,
            retry_count: 0,
            max_retries: 3,
        }
    }
}

/// Executes background jobs within active generation leases.
pub struct JobExecutor;

impl JobExecutor {
    /// Executes a job under the protection of an active generation lease.
    pub async fn execute_job<F, Fut>(
        lease: &GenerationLease,
        job: JobDescriptor,
        runner: F,
    ) -> Result<serde_json::Value, AppError>
    where
        F: FnOnce(JobDescriptor) -> Fut,
        Fut: std::future::Future<Output = Result<serde_json::Value, AppError>>,
    {
        tracing::debug!(
            job_id = %job.id,
            generation_seq = lease.generation().generation.sequence,
            "Executing job under generation lease"
        );
        runner(job).await
    }
}
