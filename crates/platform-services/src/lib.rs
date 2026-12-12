//! # EGHIL Platform Services
//!
//! Purpose: Reusable platform infrastructure and services (ADR 0051).
//!
//! Subsystems:
//! - Tenancy: multi-tenant boundary resolution and policies.
//! - Identity: credentials, sessions, and memberships.
//! - Authorization: permissions, roles, and policy evaluation.
//! - Configuration: schemas, dynamic overlays, and resolvers.
//! - Routing: route tables, matching, and handler dispatch.
//! - Persistence: repositories, transactions, migrations, and units of work.
//! - Events: event envelopes, event bus, and pub/sub.
//! - Jobs: durable jobs, queues, and retry policies.
//! - Workflows: sagas, compensation steps, and state machines.

// `result_large_err`: `AppError` is the framework's rich by-value error context
// (see crates/kernel/src/lib.rs). Boxing it would churn every caller signature.
#![allow(clippy::result_large_err)]

pub mod ai;
pub mod authorization;
pub mod cache;
pub mod compliance;
pub mod configuration;
pub mod connectors;
pub mod data;
pub mod events;
pub mod extension;
pub mod governance;
pub mod identity;
pub mod jobs;
pub mod knowledge;
pub mod metering;
pub mod notifications;
pub mod observability;
pub mod persistence;
pub mod realtime;
pub mod reconciliation;
pub mod recovery;
pub mod retrieval;
pub mod routing;
pub mod tenancy;
pub mod workflows;

// Top-level re-exports
pub use ai::{McpRuntimeHost, McpToolCallRequest, McpToolCallResponse, McpToolDefinition};
pub use authorization::{DecisionCache, Permission, PolicyEvaluator, Role};
pub use cache::TaggedCacheService;
pub use compliance::{AuditAction, AuditChainLedger, AuditRecord, GENESIS_HASH};
pub use configuration::{ConfigOverlay, ConfigResolver, ConfigSource, PlatformConfigSchema};
pub use connectors::{
    ConnectorConfig, ConnectorError, ConnectorOutcome, EnterpriseOutboundConnector,
    InMemorySecretResolver, SecretRef, SecretResolver, SsrfError, SsrfGuard,
};
pub use data::{
    CdcEvent, CdcOperation, DataQualityEngine, DataQualityRule, DataSovereigntyGovernor,
    DataSovereigntyPolicy, DataTelemetryCollector, DataTelemetryRecord,
    DeletionPropagationCoordinator, GovernedStoreTarget, IncrementalMaterializer, LegalHold,
    LineageEdge, LineageGraph, LineageNode, LineageNodeType, QualityCheckResult, QualityRuleType,
};
pub use events::{EventBus, EventEnvelope, EventId, EventPublisher};
pub use extension::{
    ConfigValue, EnterpriseExtensionPolicy, ExtensionCertificationEngine, ExtensionConfigMediator,
    ExtensionConfigSpec, ExtensionTelemetryCollector, ExtensionTelemetryRecord,
};
pub use governance::{
    ApprovalSignature, CapacityAdmissionController, CapacityAdmissionDecision, ClusterCapacity,
    CommandProposal, DualControlEngine, GenerationResourceDemand, GovernanceError,
    HeadroomReservation, ProposalState,
};
pub use identity::{
    AuthClaims, Credential, CredentialKind, DelegationAuthorityService, DelegationGrantRecord,
    DelegationGrantStore, FederatedClaims, FederatedIdentity, FederationError, GroupMappingRule,
    IdentityFederationProvider, IdentityMapping, InMemoryDelegationGrantStore, JwksKey, JwksKeySet,
    Membership, Session, SessionId, StandardIdentityFederationValidator, TokenEngine,
    VerifiedFederatedClaims,
};
pub use jobs::{DeadLetterEntry, JobDefinition, JobQueue, RetryPolicy};
pub use knowledge::{
    ConflictRecord, EnterpriseKnowledgeGraph, EntityMergeResult, EntityResolutionEngine,
    KnowledgeEdge, KnowledgeEntity,
};
pub use metering::{
    BudgetStatus as MeteringBudgetStatus, InfrastructureCostEngine, InfrastructureCostRecord,
    MeteredResource, MeteringEngine, MeteringError, MeteringRecord, TenantBudget,
};
pub use notifications::{
    ConsentRegistry, NotificationAttachment, NotificationCategory, NotificationChannel,
    NotificationEngine, NotificationMessage, NotificationReceipt, MAX_ATTACHMENT_BYTES,
};
pub use observability::{redact_sensitive_data, PrometheusMetricsRegistry, W3cTraceContext};
pub use persistence::{Migration, Repository, Transaction, UnitOfWork};
pub use realtime::{
    global_channel, presence_channel, tenant_channel, RealtimeEvent, RealtimeHub, CHANNEL_CAPACITY,
};
pub use recovery::{
    BackupComponent, BackupComponentType, BackupManifest, BackupManifestId, BackupPolicy,
    BackupScope, DrillComponentData, PointInTimeRecoveryDrill, RecoveryError, RecoveryPlan,
    RecoveryPlanner, RestoreExecutionResult, RestorePhase, RestoreType,
};
pub use retrieval::{GovernedRetriever, RetrievalCandidate};
pub use routing::{RouteMatcher, RouteTable};
pub use tenancy::{
    confirm, require_membership, selection_hint, tenant_lifecycle_action,
    tenant_lifecycle_state_key, validate_lifecycle_operation, validate_lifecycle_state_reason,
    AllocateTenantResourceCommand, CreateTenantLifecycleCommand, DurableTenantLifecycleRepository,
    InMemoryTenantLifecycleService, MembershipAuthority, PrincipalId,
    ReleaseTenantQuarantineCommand, ReleaseTenantResourceCommand, TenantContext,
    TenantElevationAdministrationService, TenantId, TenantKillSwitchRegistry,
    TenantLifecycleAdministrationService, TenantLifecycleError, TenantLifecycleService,
    TenantLifecycleState, TenantPolicy, TenantProfile, TenantQuota, TenantResolver, TenantStatus,
    TenantUsage, TransitionTenantLifecycleCommand, VersionedTenantLifecycle,
};
pub use workflows::{
    recovery_audit_hash, verify_recovery_audit_chain, ApprovalAuthorizationGrant,
    ApprovalAuthorizationRequest, ApprovalDecision, ApprovalDecisionCommit,
    ApprovalDecisionCommitResult, ApprovalDecisionRecord, ApprovalDecisionRequest,
    ApprovalExpirySweepReport, ApprovalGateExpiryRecord, ApprovalGateIntent, ApprovalGateSnapshot,
    ApprovalOperationsStore, ApprovalStore, AttemptId, AuthenticatedWorkflowActor,
    BeginCompensationCommit, CompensationIntent, CompensationOutcomeCommit, CompensationRecord,
    CompensationStartCommit, CompensationStore, CorrelationId, CreateWorkflowInstance,
    DefaultWorkflowTimerEventBuilder, DefinitionCompatibility, DefinitionDigest,
    DefinitionReference, DefinitionRegistration, DefinitionVersion, DurableWorkflowDefinition,
    DurableWorkflowEngine, DurableWorkflowExecutionLeaseStore, DurableWorkflowStep, EffectId,
    EffectKind, EffectRequestDigest, EventSequence, EventWaitRegistration, FailureClass,
    FenceGeneration, HandlerKey, InMemoryWorkflowCompensationRegistry,
    InMemoryWorkflowDefinitionRegistry, InMemoryWorkflowHandlerRegistry, InstanceVersion,
    OutcomeCertainty, PolicyVersion, ProviderIdempotencyKey, QuarantineResolution,
    RecoveryEvidenceReference, ReplaySafetyContract, RetryPolicy as WorkflowRetryPolicy,
    RunGeneration, StepAttemptIntent, StepAttemptRecord, StepAttemptState, StepAttemptStore,
    StepCompletionCommit, StepId, TimerClaimCompletion, TimerKind, TimerStore, WakeupReason,
    WorkerId, WorkflowApprovalAuthorizer, WorkflowApprovalError, WorkflowApprovalExpirySweeper,
    WorkflowApprovalService, WorkflowCheckpoint, WorkflowCheckpointRecord, WorkflowCheckpointStore,
    WorkflowCompensationContext, WorkflowCompensationError, WorkflowCompensationFuture,
    WorkflowCompensationHandler, WorkflowCompensationOutcome, WorkflowCompensationRegistryError,
    WorkflowCompensationRunOutcome, WorkflowCompensationRunReport, WorkflowCompensationRunner,
    WorkflowCompensationRunnerConfig, WorkflowContractError, WorkflowDeadlineExpiryRecord,
    WorkflowDeadlineStore, WorkflowDeadlineSweepReport, WorkflowDeadlineSweeper,
    WorkflowDeadlineSweeperError, WorkflowDefinition, WorkflowDefinitionManifest,
    WorkflowDefinitionRegistry, WorkflowDispatchError, WorkflowDispatchOutcome,
    WorkflowDispatchReport, WorkflowDispatcher, WorkflowDispatcherConfig, WorkflowEvent,
    WorkflowEventStore, WorkflowEventType, WorkflowEventWaitError, WorkflowEventWaitRecord,
    WorkflowEventWaitRegistrationRequest, WorkflowEventWaitRegistrationResult,
    WorkflowEventWaitService, WorkflowEventWaitStatus, WorkflowEventWaitStore,
    WorkflowExecutionLeaseStore, WorkflowHandlerRegistryError, WorkflowId, WorkflowInstanceId,
    WorkflowInstanceRecord, WorkflowLease, WorkflowOperatorRecoveryAuthorizer,
    WorkflowOperatorRecoveryError, WorkflowOperatorRecoveryExpirySweeper,
    WorkflowOperatorRecoveryService, WorkflowOperatorRecoveryStore, WorkflowPortError,
    WorkflowRecoveryActionId, WorkflowRecoveryActionRecord, WorkflowRecoveryActionStatus,
    WorkflowRecoveryApprovalId, WorkflowRecoveryAuditRecord, WorkflowRecoveryAuthorizationGrant,
    WorkflowRecoveryAuthorizationRequest, WorkflowRecoveryDecisionCommand,
    WorkflowRecoveryDecisionRecord, WorkflowRecoveryDecisionRequest, WorkflowRecoveryExpiryReport,
    WorkflowRecoveryOperation, WorkflowRecoveryReasonCode, WorkflowRecoverySubmissionRequest,
    WorkflowRecoverySubmitCommand, WorkflowRepository, WorkflowScope, WorkflowSignalAcceptance,
    WorkflowSignalAuthorizationGrant, WorkflowSignalAuthorizationRequest, WorkflowSignalAuthorizer,
    WorkflowSignalCommand, WorkflowSignalRecord, WorkflowSignalRequest, WorkflowSignalStatus,
    WorkflowState, WorkflowStep, WorkflowStepContext, WorkflowStepFuture, WorkflowStepHandler,
    WorkflowStepManifest, WorkflowStepOutcome, WorkflowTimer, WorkflowTimerClaim,
    WorkflowTimerEventBuilder, WorkflowTimerEventBuilderFuture, WorkflowTimerWorker,
    WorkflowTimerWorkerConfig, WorkflowTimerWorkerError, WorkflowTimerWorkerReport,
    WorkflowTransitionCommit, WorkflowWakeup, MAX_EVENT_CORRELATION_KEY_BYTES,
    MAX_EVENT_WAIT_TIMEOUT_MS, MAX_OPERATOR_RECOVERY_APPROVALS,
    MAX_OPERATOR_RECOVERY_BREAK_GLASS_TTL_MS, MAX_OPERATOR_RECOVERY_EVIDENCE_BYTES,
    MAX_OPERATOR_RECOVERY_TTL_MS, MAX_SIGNAL_RETENTION_MS, MAX_WORKFLOW_SIGNAL_PAYLOAD_BYTES,
    MIN_OPERATOR_RECOVERY_APPROVALS, MIN_OPERATOR_RECOVERY_TTL_MS, OPERATOR_RECOVERY_ZERO_HASH,
};
