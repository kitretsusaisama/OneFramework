//! Workflows, sagas, state machines, and compensation logic.

pub mod approval_ops;
pub mod compensation;
pub mod compensation_runner;
pub mod contracts;
pub mod definition_registry;
pub mod dispatcher;
pub mod event_wait_ops;
pub mod job_bridge;
pub mod operator_recovery_ops;
pub mod operator_recovery_execution;
pub mod operator_recovery_handlers;
pub mod engine;
pub mod state_machine;
pub mod step;
pub mod timer_ops;
pub mod workflow_definition;

pub use compensation::CompensationFuture;
pub use engine::{
    DurableCompensationFn, DurableCompensationFuture, DurableStepFn, DurableStepFuture,
    DurableWorkflowDefinition, DurableWorkflowEngine, DurableWorkflowInstance, DurableWorkflowStep,
    WorkflowCheckpoint, WorkflowError,
};
pub use state_machine::WorkflowState;
pub use step::WorkflowStep;
pub use workflow_definition::WorkflowDefinition;

pub use contracts::{
    validate_lease_ttl, validate_page_size, validate_payload, ApprovalDecision,
    ApprovalGateExpiryRecord, ApprovalGateSnapshot, ApprovalOperationsStore,
    ApprovalDecisionCommit, ApprovalDecisionCommitResult, ApprovalDecisionRecord, ApprovalGateIntent,
    ApprovalStore, AttemptId, BeginCompensationCommit,
    CompensationIntent, CompensationOutcomeCommit, CompensationStartCommit,
    CompensationRecord, CompensationStore, CreateWorkflowInstance, WorkflowDeadlineExpiryRecord, WorkflowDeadlineStore,
    DefinitionCompatibility, DefinitionDigest, DefinitionReference, DefinitionRegistration,
    DurableWorkflowExecutionLeaseStore,
    DefinitionVersion, EffectId, EffectKind, EffectRequestDigest, EventSequence, FailureClass, FenceGeneration, PrincipalId,
    HandlerKey, InstanceVersion, OutcomeCertainty, PolicyVersion, RetryPolicy,
    RunGeneration, StepAttemptIntent, StepAttemptRecord, StepAttemptState, StepAttemptStore,
    StepCompletionCommit, StepId, TimerClaimCompletion, TimerStore, WorkerId, WorkflowCheckpointRecord,
    WorkflowCheckpointStore, WorkflowDefinitionManifest, WorkflowDefinitionRegistry,
    WorkflowEvent, WorkflowEventStore, WorkflowExecutionLeaseStore, WorkflowId, WorkflowInstanceId,
    EventWaitRegistration, WorkflowEventWaitRecord, WorkflowEventWaitRegistrationResult, WorkflowEventWaitStatus,
    WorkflowEventWaitStore, WorkflowSignalCommand, WorkflowSignalRecord, WorkflowSignalAcceptance, WorkflowSignalStatus,
    WorkflowInstanceRecord, WorkflowLease, WorkflowPortError, WorkflowPortFuture, WorkflowRepository,
    WorkflowScope, WorkflowStepManifest, WorkflowTimer, WorkflowTimerClaim, WorkflowTransitionCommit,
    WorkflowCompensationWorkDiscovery,
    WorkflowWakeup, WorkflowEventType, TimerKind, WakeupReason, WorkflowContractError,
    CorrelationId,
    MAX_EVENT_PAGE_SIZE, MAX_EVENT_PAYLOAD_BYTES, MAX_LEASE_TTL_MS, MAX_MANIFEST_BYTES,
    MAX_RETRY_ATTEMPTS, MAX_RETRY_DELAY_MS, MAX_STEP_FAN_OUT, MAX_STEP_TIMEOUT_MS,
    MAX_STEPS_PER_WORKFLOW, MAX_WORKFLOW_KEY_BYTES, MAX_WORKFLOW_PAYLOAD_BYTES,
    MAX_WORKFLOW_RUNTIME_MS, MIN_LEASE_TTL_MS, MAX_EVENT_WAIT_TIMEOUT_MS, MAX_SIGNAL_RETENTION_MS,
    MAX_EVENT_CORRELATION_KEY_BYTES, MAX_WORKFLOW_SIGNAL_PAYLOAD_BYTES,
};
pub use definition_registry::InMemoryWorkflowDefinitionRegistry;

// KF06 CONT-04 bounded dispatcher and version-pinned handler registry.
pub use dispatcher::{
    InMemoryWorkflowHandlerRegistry, WorkflowDispatchError, WorkflowDispatchOutcome,
    WorkflowDispatchReport, WorkflowDispatcher, WorkflowDispatcherConfig,
    WorkflowHandlerRegistryError, WorkflowStepContext, WorkflowStepFuture,
    WorkflowStepHandler, WorkflowStepOutcome,
};

// KF06 CONT-04-02 durable dispatch-job envelope.
pub use job_bridge::{
    WorkflowDispatchJobPayload, WORKFLOW_DISPATCH_DEADLINE_MS, WORKFLOW_DISPATCH_JOB_NAME,
    WORKFLOW_DISPATCH_JOB_SCHEMA, WORKFLOW_DISPATCH_MAX_ATTEMPTS, WORKFLOW_DISPATCH_QUEUE,
};

// KF06 CONT-05-02 bounded durable saga compensation runner.
pub use compensation_runner::{
    InMemoryWorkflowCompensationRegistry, WorkflowCompensationContext,
    WorkflowCompensationError, WorkflowCompensationFuture, WorkflowCompensationHandler,
    WorkflowCompensationOutcome, WorkflowCompensationRegistryError,
    WorkflowCompensationRunOutcome, WorkflowCompensationRunReport,
    WorkflowCompensationRunner, WorkflowCompensationRunnerConfig,
};

// KF06 CONT-05-03-02-01 bounded timer worker and workflow deadline sweeper.
pub use timer_ops::{
    DefaultWorkflowTimerEventBuilder, WorkflowDeadlineSweepReport,
    WorkflowDeadlineSweeper, WorkflowDeadlineSweeperError,
    WorkflowTimerEventBuilder, WorkflowTimerEventBuilderFuture,
    WorkflowTimerWorker, WorkflowTimerWorkerConfig, WorkflowTimerWorkerError,
    WorkflowTimerWorkerReport,
};

// KF06 CONT-05-03-01 authenticated approval operations and expiry sweeps.
pub use approval_ops::{
    ApprovalAuthorizationGrant, ApprovalAuthorizationRequest, ApprovalDecisionRequest,
    ApprovalExpirySweepReport, AuthenticatedWorkflowActor, WorkflowApprovalAuthorizer,
    WorkflowApprovalError, WorkflowApprovalExpirySweeper, WorkflowApprovalService,
};

// KF06 CONT-05-03-02-02 authenticated durable event waits and signal matching.
pub use event_wait_ops::{
    WorkflowEventWaitError, WorkflowEventWaitRegistrationRequest, WorkflowEventWaitService,
    WorkflowSignalAuthorizationGrant, WorkflowSignalAuthorizationRequest, WorkflowSignalAuthorizer,
    WorkflowSignalRequest,
};

// KF06 CONT-05-04-01 governed operator recovery request/dual-control ledger.
pub use operator_recovery_ops::{
    verify_recovery_audit_chain, ProviderIdempotencyKey, QuarantineResolution,
    RecoveryEvidenceReference, ReplaySafetyContract, WorkflowOperatorRecoveryAuthorizer,
    WorkflowOperatorRecoveryError,
    WorkflowOperatorRecoveryExpirySweeper, WorkflowOperatorRecoveryService,
    WorkflowOperatorRecoveryStore, WorkflowRecoveryActionId, WorkflowRecoveryActionRecord,
    WorkflowRecoveryActionStatus, WorkflowRecoveryApprovalId, WorkflowRecoveryAuditRecord,
    WorkflowRecoveryAuthorizationGrant, WorkflowRecoveryAuthorizationRequest,
    WorkflowRecoveryDecisionCommand, WorkflowRecoveryDecisionRecord, WorkflowRecoveryDecisionRequest,
    WorkflowRecoverySubmitCommand, WorkflowRecoveryExpiryReport, recovery_audit_hash,
    OPERATOR_RECOVERY_ZERO_HASH, MAX_OPERATOR_RECOVERY_EVIDENCE_BYTES,
    WorkflowRecoveryOperation, WorkflowRecoveryReasonCode, WorkflowRecoverySubmissionRequest,
    MAX_OPERATOR_RECOVERY_APPROVALS, MAX_OPERATOR_RECOVERY_TTL_MS,
    MAX_OPERATOR_RECOVERY_BREAK_GLASS_TTL_MS,
    MIN_OPERATOR_RECOVERY_APPROVALS, MIN_OPERATOR_RECOVERY_TTL_MS,
};

// KF06 CONT-05-04-02-01 fenced execution claim and lease lifecycle.
pub use operator_recovery_execution::{
    AuthenticatedWorkflowRecoveryWorker, WorkflowOperatorRecoveryExecutionStore,
    WorkflowRecoveryExecutionAuthorizationGrant, WorkflowRecoveryExecutionAuthorizationRequest,
    WorkflowRecoveryExecutionAuthorizer, WorkflowRecoveryExecutionClaimCommand,
    WorkflowRecoveryExecutionError, WorkflowRecoveryExecutionFinishCommand,
    WorkflowRecoveryExecutionOutcome, WorkflowRecoveryExecutionRecord,
    WorkflowRecoveryExecutionRenewCommand, WorkflowRecoveryExecutionService,
    WorkflowRecoveryExecutionStatus, MAX_RECOVERY_EXECUTION_ATTEMPTS,
    MAX_RECOVERY_EXECUTION_SWEEP_BATCH,
};


// KF06 CONT-05-04-02-02-01 operation-specific recovery handler contracts and preflight executor.
pub use operator_recovery_handlers::{
    InMemoryWorkflowRecoveryHandlerRegistry, WorkflowRecoveryHandlerContext,
    WorkflowRecoveryHandlerError, WorkflowRecoveryMigrationHandler,
    WorkflowRecoveryMigrationResult, WorkflowRecoveryOperationCommitCommand,
    WorkflowRecoveryOperationCommitReceipt, WorkflowRecoveryOperationCommitStore,
    WorkflowRecoveryOperationExecutor, WorkflowRecoveryOperationRunOutcome,
    WorkflowRecoveryPreparedMutation, WorkflowRecoveryProjectionFuture,
    WorkflowRecoveryProjectionHandler, WorkflowRecoveryProjectionResult,
    WorkflowRecoveryProviderReplayGateway,
    WorkflowRecoveryProviderReplayOutcome, WorkflowRecoveryProviderReplayRequest,
    WorkflowRecoveryQuarantineProof, WorkflowRecoveryQuarantineVerifier,
    WorkflowRecoveryResourceFenceSubject, WorkflowRecoverySourceStore,
    WorkflowRecoveryTargetState,
};
