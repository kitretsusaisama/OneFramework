//! Canonical durable-job envelope for KF06 workflow wake-ups (CONT-04-02).
//!
//! The payload intentionally contains only immutable routing identity. Executable
//! handlers are resolved later from the exact definition digest and step ID by
//! `WorkflowDispatcher`; no code pointer or handler closure crosses the queue.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::contracts::{WorkflowContractError, WorkflowWakeup, MAX_RETRY_DELAY_MS};

pub const WORKFLOW_DISPATCH_JOB_SCHEMA: &str = "kelson.workflow.dispatch-job.v1";
pub const WORKFLOW_DISPATCH_JOB_NAME: &str = "platform.workflow.dispatch.v1";
pub const WORKFLOW_DISPATCH_QUEUE: &str = "workflow";
pub const WORKFLOW_DISPATCH_MAX_ATTEMPTS: u32 = 16;
pub const WORKFLOW_DISPATCH_DEADLINE_MS: i64 = 30 * 24 * 60 * 60 * 1_000;

/// Durable queue payload derived from one transactional workflow wake-up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowDispatchJobPayload {
    pub schema: String,
    pub wakeup: WorkflowWakeup,
}

impl WorkflowDispatchJobPayload {
    pub fn from_wakeup(wakeup: WorkflowWakeup) -> Result<Self, WorkflowContractError> {
        let payload = Self {
            schema: WORKFLOW_DISPATCH_JOB_SCHEMA.to_owned(),
            wakeup,
        };
        payload.validate()?;
        Ok(payload)
    }

    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.wakeup.scope.validate()?;
        if self.schema != WORKFLOW_DISPATCH_JOB_SCHEMA
            || self.wakeup.event_id.is_nil()
            || self.wakeup.instance_id.0.is_nil()
            || self.wakeup.not_before_delay_ms > MAX_RETRY_DELAY_MS
        {
            return Err(WorkflowContractError::InvalidWakeupScope);
        }
        Ok(())
    }

    /// Stable queue identity. Scope is included because event UUID uniqueness is
    /// scoped by tenant/platform in the workflow ledger, not globally assumed.
    pub fn durable_job_id(&self) -> Uuid {
        let scope_key = match &self.wakeup.scope {
            super::contracts::WorkflowScope::Platform => "platform".to_owned(),
            super::contracts::WorkflowScope::Tenant(tenant) => format!("tenant:{}", tenant.0),
        };
        let material = format!(
            "{}:{}:{}",
            WORKFLOW_DISPATCH_JOB_SCHEMA, scope_key, self.wakeup.event_id
        );
        Uuid::new_v5(&Uuid::NAMESPACE_OID, material.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::contracts::{WakeupReason, WorkflowInstanceId, WorkflowScope};
    use kernel::identity::TenantId;

    fn wakeup(scope: WorkflowScope, event_id: Uuid) -> WorkflowWakeup {
        WorkflowWakeup {
            event_id,
            scope,
            instance_id: WorkflowInstanceId(Uuid::now_v7()),
            reason: WakeupReason::parse("workflow.step.ready").unwrap(),
            not_before_delay_ms: 0,
        }
    }

    #[test]
    fn durable_job_identity_is_stable_and_scope_qualified() {
        let event = Uuid::now_v7();
        let platform =
            WorkflowDispatchJobPayload::from_wakeup(wakeup(WorkflowScope::Platform, event))
                .unwrap();
        let tenant_a = WorkflowDispatchJobPayload::from_wakeup(wakeup(
            WorkflowScope::Tenant(TenantId(Uuid::now_v7())),
            event,
        ))
        .unwrap();
        let tenant_b = WorkflowDispatchJobPayload::from_wakeup(wakeup(
            WorkflowScope::Tenant(TenantId(Uuid::now_v7())),
            event,
        ))
        .unwrap();
        assert_eq!(platform.durable_job_id(), platform.durable_job_id());
        assert_ne!(platform.durable_job_id(), tenant_a.durable_job_id());
        assert_ne!(tenant_a.durable_job_id(), tenant_b.durable_job_id());
    }

    #[test]
    fn payload_rejects_nil_event_and_oversized_delay() {
        let mut invalid = wakeup(WorkflowScope::Platform, Uuid::nil());
        assert!(WorkflowDispatchJobPayload::from_wakeup(invalid.clone()).is_err());
        invalid.event_id = Uuid::now_v7();
        invalid.not_before_delay_ms = MAX_RETRY_DELAY_MS + 1;
        assert!(WorkflowDispatchJobPayload::from_wakeup(invalid).is_err());
    }
}
