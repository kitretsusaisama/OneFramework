//! # KELSON Platform Services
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
    CommandProposal, DualControlEngine, GenerationResourceDemand, GovernanceError, HeadroomReservation,
    ProposalState,
};
pub use identity::{
    AuthClaims, Credential, CredentialKind, DelegationAuthorityService, DelegationGrantRecord,
    DelegationGrantStore, FederatedClaims, FederatedIdentity, FederationError,
    GroupMappingRule, IdentityFederationProvider, IdentityMapping, JwksKey, JwksKeySet,
    InMemoryDelegationGrantStore, Membership, Session, SessionId,
    StandardIdentityFederationValidator, TokenEngine,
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
    confirm, require_membership, selection_hint, AllocateTenantResourceCommand,
    CreateTenantLifecycleCommand, DurableTenantLifecycleRepository, InMemoryTenantLifecycleService, MembershipAuthority,
    ReleaseTenantQuarantineCommand, ReleaseTenantResourceCommand,
    PrincipalId, TenantContext, TenantId, TenantKillSwitchRegistry, TenantLifecycleError,
    TenantElevationAdministrationService, TenantLifecycleAdministrationService,
    TenantLifecycleService, TenantLifecycleState,
    TenantPolicy, TenantProfile, TenantQuota,
    TenantResolver, TenantStatus, TenantUsage, TransitionTenantLifecycleCommand,
    VersionedTenantLifecycle, tenant_lifecycle_action, tenant_lifecycle_state_key, validate_lifecycle_operation, validate_lifecycle_state_reason,
};
pub use workflows::{
    ApprovalDecision, ApprovalDecisionCommit, ApprovalDecisionCommitResult, ApprovalDecisionRecord,
    ApprovalGateIntent, ApprovalGateExpiryRecord, ApprovalGateSnapshot, ApprovalOperationsStore,
    WorkflowDeadlineExpiryRecord, WorkflowDeadlineStore,
    ApprovalStore, AttemptId, BeginCompensationCommit, CompensationIntent,
    CompensationOutcomeCommit, CompensationStartCommit, CompensationRecord, CompensationStore, CorrelationId,
    FailureClass,
    CreateWorkflowInstance, DefinitionCompatibility, DefinitionDigest, DefinitionReference,
    DefinitionRegistration, DefinitionVersion, DurableWorkflowDefinition, DurableWorkflowEngine,
    DurableWorkflowExecutionLeaseStore,
    DurableWorkflowStep, EffectId, EffectKind, EffectRequestDigest, EventSequence, FenceGeneration, HandlerKey,
    InMemoryWorkflowDefinitionRegistry, InstanceVersion, OutcomeCertainty, PolicyVersion,
    RetryPolicy as WorkflowRetryPolicy, RunGeneration, StepAttemptIntent, StepAttemptRecord,
    StepAttemptState, StepAttemptStore, StepCompletionCommit, StepId, TimerClaimCompletion, TimerStore,
    WorkerId, WorkflowCheckpoint, WorkflowCheckpointRecord, WorkflowCheckpointStore,
    WorkflowDefinition, WorkflowDefinitionManifest, WorkflowDefinitionRegistry, WorkflowEvent,
    WorkflowEventStore, WorkflowExecutionLeaseStore, WorkflowId, WorkflowInstanceId,
    WorkflowInstanceRecord, WorkflowLease, WorkflowPortError, WorkflowRepository, WorkflowScope,
    WorkflowState, WorkflowStep, WorkflowStepManifest, WorkflowTimer, WorkflowTimerClaim,
    WorkflowContractError, WorkflowEventType, TimerKind, WakeupReason,
    ApprovalAuthorizationGrant, ApprovalAuthorizationRequest, ApprovalDecisionRequest,
    ApprovalExpirySweepReport, AuthenticatedWorkflowActor, WorkflowApprovalAuthorizer,
    WorkflowApprovalError, WorkflowApprovalExpirySweeper, WorkflowApprovalService,
    WorkflowTransitionCommit, WorkflowWakeup,
    InMemoryWorkflowHandlerRegistry, WorkflowDispatchError, WorkflowDispatchOutcome,
    WorkflowDispatchReport, WorkflowDispatcher, WorkflowDispatcherConfig,
    WorkflowHandlerRegistryError, WorkflowStepContext, WorkflowStepFuture,
    WorkflowStepHandler, WorkflowStepOutcome,
    InMemoryWorkflowCompensationRegistry, WorkflowCompensationContext,
    WorkflowCompensationError, WorkflowCompensationFuture, WorkflowCompensationHandler,
    WorkflowCompensationOutcome, WorkflowCompensationRegistryError,
    WorkflowCompensationRunOutcome, WorkflowCompensationRunReport,
    WorkflowCompensationRunner, WorkflowCompensationRunnerConfig,
    DefaultWorkflowTimerEventBuilder, WorkflowDeadlineSweepReport,
    WorkflowDeadlineSweeper, WorkflowDeadlineSweeperError,
    WorkflowTimerEventBuilder, WorkflowTimerEventBuilderFuture,
    WorkflowTimerWorker, WorkflowTimerWorkerConfig, WorkflowTimerWorkerError,
    WorkflowTimerWorkerReport,
    EventWaitRegistration, WorkflowEventWaitRecord, WorkflowEventWaitRegistrationResult,
    WorkflowEventWaitStatus, WorkflowEventWaitStore, WorkflowSignalCommand,
    WorkflowSignalRecord, WorkflowSignalAcceptance, WorkflowSignalStatus,
    WorkflowEventWaitError, WorkflowEventWaitRegistrationRequest, WorkflowEventWaitService,
    WorkflowSignalAuthorizationGrant, WorkflowSignalAuthorizationRequest,
    WorkflowSignalAuthorizer, WorkflowSignalRequest,
    MAX_EVENT_WAIT_TIMEOUT_MS, MAX_SIGNAL_RETENTION_MS, MAX_EVENT_CORRELATION_KEY_BYTES,
    MAX_WORKFLOW_SIGNAL_PAYLOAD_BYTES,
    ProviderIdempotencyKey, QuarantineResolution, RecoveryEvidenceReference, ReplaySafetyContract,
    WorkflowOperatorRecoveryAuthorizer, WorkflowOperatorRecoveryError,
    WorkflowOperatorRecoveryExpirySweeper, WorkflowOperatorRecoveryService,
    WorkflowOperatorRecoveryStore, WorkflowRecoveryActionId, WorkflowRecoveryActionRecord,
    WorkflowRecoveryActionStatus, WorkflowRecoveryApprovalId, WorkflowRecoveryAuditRecord,
    WorkflowRecoveryAuthorizationGrant, WorkflowRecoveryAuthorizationRequest,
    WorkflowRecoveryDecisionCommand, WorkflowRecoveryDecisionRecord, WorkflowRecoveryDecisionRequest,
    WorkflowRecoveryExpiryReport, WorkflowRecoveryOperation, WorkflowRecoveryReasonCode,
    WorkflowRecoverySubmissionRequest, WorkflowRecoverySubmitCommand,
    verify_recovery_audit_chain, recovery_audit_hash,
    OPERATOR_RECOVERY_ZERO_HASH, MIN_OPERATOR_RECOVERY_APPROVALS,
    MAX_OPERATOR_RECOVERY_APPROVALS, MIN_OPERATOR_RECOVERY_TTL_MS,
    MAX_OPERATOR_RECOVERY_TTL_MS, MAX_OPERATOR_RECOVERY_BREAK_GLASS_TTL_MS,
    MAX_OPERATOR_RECOVERY_EVIDENCE_BYTES,
};
