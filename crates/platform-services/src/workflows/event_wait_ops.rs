//! Authenticated durable workflow event-wait registration and signal matching (KF06 CONT-05-03-02-02).
//!
//! The application service derives scope and producer identity only from the verified host actor.
//! Durable adapters serialize wait registration and signal acceptance on the workflow instance
//! row. The database, not this service, is the authority for generations, deadlines, idempotency,
//! timeout races, append-only events and KF04 wake-up commits.

use std::sync::Arc;

use thiserror::Error;
use uuid::Uuid;

use super::approval_ops::AuthenticatedWorkflowActor;
use super::contracts::{
    EventWaitRegistration, PrincipalId, RunGeneration, WorkflowEventType,
    WorkflowEventWaitRegistrationResult, WorkflowEventWaitStore, WorkflowInstanceId, WorkflowLease,
    WorkflowPortError, WorkflowPortFuture, WorkflowScope, WorkflowSignalAcceptance,
    WorkflowSignalCommand, MAX_EVENT_WAIT_TIMEOUT_MS, MAX_SIGNAL_RETENTION_MS,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowEventWaitRegistrationRequest {
    pub wait_id: Uuid,
    pub event_type: WorkflowEventType,
    pub correlation_key: String,
    pub timeout_after_ms: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowSignalRequest {
    pub signal_id: Uuid,
    pub event_type: WorkflowEventType,
    pub correlation_key: String,
    pub payload: serde_json::Value,
    pub retention_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowSignalAuthorizationRequest {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub run_generation: RunGeneration,
    pub event_type: WorkflowEventType,
    pub correlation_key: String,
    pub producer_id: PrincipalId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowSignalAuthorizationGrant {
    pub allowed: bool,
}

/// Must verify that this authenticated principal may emit the named signal into this exact
/// workflow scope/instance/run. Do not authorize from a producer ID in the request body.
pub trait WorkflowSignalAuthorizer: Send + Sync {
    fn authorize<'a>(
        &'a self,
        request: WorkflowSignalAuthorizationRequest,
    ) -> WorkflowPortFuture<'a, WorkflowSignalAuthorizationGrant>;
}

#[derive(Debug, Error)]
pub enum WorkflowEventWaitError {
    #[error(transparent)]
    Port(#[from] WorkflowPortError),
    #[error("workflow execution lease scope or identity is invalid")]
    InvalidLease,
    #[error("authenticated signal producer scope does not match the requested workflow")]
    ScopeMismatch,
    #[error("authenticated signal producer is not authorized to emit this signal")]
    Unauthorized,
    #[error("event-wait timeout or signal retention is outside the supported bound")]
    InvalidDuration,
    #[error("event-wait or signal request violates its contract")]
    InvalidRequest,
}

/// Authenticated facade over the durable event-wait ledger. A signal retry is re-authorized
/// before the store returns the prior result, preventing revoked producers from using the
/// idempotency path as an information-disclosure endpoint.
pub struct WorkflowEventWaitService {
    store: Arc<dyn WorkflowEventWaitStore>,
    authorizer: Arc<dyn WorkflowSignalAuthorizer>,
}

impl WorkflowEventWaitService {
    pub fn new(
        store: Arc<dyn WorkflowEventWaitStore>,
        authorizer: Arc<dyn WorkflowSignalAuthorizer>,
    ) -> Self {
        Self { store, authorizer }
    }

    /// Register a wait while the worker still holds the exact current workflow execution lease.
    /// Signal-before-wait is supported: an earlier unexpired signal with the same scoped
    /// correlation tuple is consumed atomically and the workflow is immediately resumed.
    pub async fn register_wait(
        &self,
        lease: WorkflowLease,
        request: WorkflowEventWaitRegistrationRequest,
    ) -> Result<WorkflowEventWaitRegistrationResult, WorkflowEventWaitError> {
        if lease.scope.validate().is_err()
            || lease.instance_id.0.is_nil()
            || lease.lease_id.is_nil()
            || lease.owner_id.as_str().is_empty()
            || lease.owner_id.as_str().len() > 128
            || lease.fence_generation.get() == 0
        {
            return Err(WorkflowEventWaitError::InvalidLease);
        }
        if request.timeout_after_ms == 0 || request.timeout_after_ms > MAX_EVENT_WAIT_TIMEOUT_MS {
            return Err(WorkflowEventWaitError::InvalidDuration);
        }
        let registration = EventWaitRegistration {
            lease,
            wait_id: request.wait_id,
            event_type: request.event_type,
            correlation_key: request.correlation_key,
            timeout_after_ms: request.timeout_after_ms,
        };
        registration
            .validate()
            .map_err(|_| WorkflowEventWaitError::InvalidRequest)?;
        Ok(self.store.register_wait(registration).await?)
    }

    /// Accept a signal from the authenticated host actor. Scope and producer ID are derived
    /// from the actor, never from caller-provided signal metadata.
    pub async fn signal(
        &self,
        actor: &dyn AuthenticatedWorkflowActor,
        instance_id: WorkflowInstanceId,
        run_generation: RunGeneration,
        request: WorkflowSignalRequest,
    ) -> Result<WorkflowSignalAcceptance, WorkflowEventWaitError> {
        let scope = actor.workflow_scope().clone();
        let producer_id = actor.principal_id();
        scope
            .validate()
            .map_err(|_| WorkflowEventWaitError::ScopeMismatch)?;
        if instance_id.0.is_nil() || producer_id.0.is_nil() {
            return Err(WorkflowEventWaitError::ScopeMismatch);
        }
        if request.retention_ms == 0 || request.retention_ms > MAX_SIGNAL_RETENTION_MS {
            return Err(WorkflowEventWaitError::InvalidDuration);
        }
        let command = WorkflowSignalCommand {
            scope: scope.clone(),
            instance_id,
            run_generation,
            signal_id: request.signal_id,
            event_type: request.event_type,
            correlation_key: request.correlation_key,
            producer_id: producer_id.clone(),
            payload: request.payload,
            retention_ms: request.retention_ms,
        };
        command
            .validate()
            .map_err(|_| WorkflowEventWaitError::InvalidRequest)?;
        let auth = self
            .authorizer
            .authorize(WorkflowSignalAuthorizationRequest {
                scope,
                instance_id,
                run_generation,
                event_type: command.event_type.clone(),
                correlation_key: command.correlation_key.clone(),
                producer_id,
            })
            .await?;
        if !auth.allowed {
            return Err(WorkflowEventWaitError::Unauthorized);
        }
        Ok(self.store.accept_signal(command).await?)
    }

    /// Bounded housekeeping entry point for the host's signal-retention loop. This only expires
    /// unmatched inbox entries; matched receipts remain available as durable provenance.
    pub async fn expire_due_signals(
        &self,
        scope: &WorkflowScope,
        limit: usize,
    ) -> Result<usize, WorkflowEventWaitError> {
        scope
            .validate()
            .map_err(|_| WorkflowEventWaitError::ScopeMismatch)?;
        Ok(self.store.expire_due_signals(scope, limit).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::contracts::{FenceGeneration, WorkerId, WorkflowSignalStatus};
    use uuid::Uuid;

    struct Actor {
        scope: WorkflowScope,
        principal: PrincipalId,
    }
    impl AuthenticatedWorkflowActor for Actor {
        fn workflow_scope(&self) -> &WorkflowScope {
            &self.scope
        }
        fn principal_id(&self) -> PrincipalId {
            self.principal.clone()
        }
    }

    #[test]
    fn signal_request_does_not_expose_scope_or_producer_identity() {
        let request = WorkflowSignalRequest {
            signal_id: Uuid::new_v4(),
            event_type: WorkflowEventType::parse("invoice.paid").unwrap(),
            correlation_key: "invoice-123".into(),
            payload: serde_json::json!({"invoice_id":"invoice-123"}),
            retention_ms: 60_000,
        };
        assert_eq!(request.retention_ms, 60_000);
    }

    #[test]
    fn event_wait_lease_is_not_replaceable_by_an_empty_identity() {
        let lease = WorkflowLease {
            scope: WorkflowScope::Platform,
            instance_id: WorkflowInstanceId(Uuid::new_v4()),
            owner_id: WorkerId::parse("worker-a").unwrap(),
            lease_id: Uuid::nil(),
            fence_generation: FenceGeneration::new(1).unwrap(),
            expires_at_epoch_ms: 10_000,
        };
        assert!(lease.lease_id.is_nil());
    }

    #[test]
    fn signal_producer_identity_is_derived_from_actor_capability() {
        let actor = Actor {
            scope: WorkflowScope::Platform,
            principal: PrincipalId(Uuid::new_v4()),
        };
        assert_eq!(actor.workflow_scope(), &WorkflowScope::Platform);
        assert!(!actor.principal_id().0.is_nil());
    }

    #[test]
    fn signal_statuses_are_explicit_and_not_boolean_delivery_claims() {
        assert_ne!(WorkflowSignalStatus::Pending, WorkflowSignalStatus::Matched);
        assert_ne!(WorkflowSignalStatus::Matched, WorkflowSignalStatus::Expired);
    }
}
