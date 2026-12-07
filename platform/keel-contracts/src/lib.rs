//! # kelson-contracts
//! The public contract traits (11-SPEC §10). This is the surface modules implement;
//! everything else stays crate-private until proven.

pub mod api_registry;
pub mod appointments;
pub mod erasure;
pub mod key_agent;
pub mod messaging;
pub mod module_activation;
pub mod runtime_activation;
pub mod runtime_fleet_trust;
pub mod runtime_serving_fleet;
pub mod runtime_serving_node;
pub mod secrets;
pub mod webhooks;

pub use appointments::{
    Appointment, AppointmentRepository, AppointmentStatus, InMemoryAppointmentRepository,
};
pub use erasure::{ErasurePort, ErasureReport};
pub use messaging::{MessagingDelivery, MessagingEnvelope, MessagingPort, PublishReceipt};
pub use module_activation::{DenyAllModuleActivation, ModuleActivation, MODULE_CAPABILITY_PREFIX};
pub use runtime_activation::{
    validate_authority_key, RuntimeActivationAuthority, RuntimeActivationIntent,
    RuntimeActivationState, RuntimeActivationStatus, RuntimeGenerationRef,
};
pub use secrets::{
    DynamicSecretProvider, LeasedSecret, ProviderId, RotationEvent, SecretError, SecretLeaseHandle,
    SecretLeaseId, SecretLeaseRequest, SecretMetadata, SecretProvider, SecretRef, SecretVersion,
    StalePolicy, WatchHandle,
};
pub use webhooks::{WebhookStore, WebhookSubscription};

use keel_context::ExecutionContext;
use keel_foundation::{AppError, BoxFuture, DeltaKind, ExecutionProfileKind, IdempotencyKey};

/// A write intention. No HTTP concepts inside — commands are transport-agnostic.
/// `OPERATION` is the stable contract id (`module.operation`).
pub trait Command: Send + Sync + 'static {
    type Output: Send;
    const OPERATION: &'static str;
    const PROFILE: ExecutionProfileKind;
    /// Required capability (module-local name). None for authenticated-only ops.
    const CAPABILITY: Option<&'static str> = None;
}

/// A read intention. Prefer projections over aggregate hydration where cheaper.
pub trait Query: Send + Sync + 'static {
    type Output: Send;
    const OPERATION: &'static str;
}

/// A business fact. Emitted only post-commit via the outbox (D-53).
pub trait DomainEvent: Send + Sync + 'static {
    const NAME: &'static str;
    const STREAM: DeltaKind = DeltaKind::Data;
}

/// A durable execution (not "a queue job"). Retries/deadlines are execution-level.
pub trait Job: Send + Sync + 'static {
    const NAME: &'static str;
    const MAX_ATTEMPTS: u32 = 3;
}

/// Response representation (MVVM View → wire). Decouples domain from HTTP shape.
pub trait Resource: Sized + Send + 'static {
    type Source;
    fn from_source(source: &Self::Source) -> Self;
}

/// Outcome of one authorization decision. Security (L1) owns the decision
/// boundary (STAGE-0-SPEC §3); the execution kernel only consumes it.
#[derive(Debug, Clone)]
pub struct AuthzDecision {
    pub allowed: bool,
    pub reason: Option<String>,
    /// Which rule produced the decision (diagnostic chain).
    pub via: &'static str,
}

impl AuthzDecision {
    pub fn allow(via: &'static str) -> Self {
        Self {
            allowed: true,
            reason: None,
            via,
        }
    }
    pub fn deny(via: &'static str, reason: impl Into<String>) -> Self {
        Self {
            allowed: false,
            reason: Some(reason.into()),
            via,
        }
    }
}

/// Authorization-relevant projection of an `ExecutionPlan`. Lives here (not in
/// the engine) so the security layer can implement the port without depending
/// on the execution layer.
#[derive(Debug, Clone, Default)]
pub struct AuthzRequest<'a> {
    /// Required capability (`module.operation`). None = authenticated-only op.
    pub capability: Option<&'a str>,
    /// Resource owner scope path, populated from the compiled operation plan.
    pub resource_owner_path: Option<&'a str>,
    /// Resource lifecycle state captured for state-sensitive operations.
    pub resource_state: Option<&'a str>,
    /// Runtime module enablement. None means the operation is not module-gated.
    ///
    /// **Advisory only.** The caller that builds this request (the execution
    /// engine) has no tenant activation source, so a value here is not a
    /// decision. `PolicyAuthz` ignores it and resolves the module against the
    /// tenant's hydrated `AccessSnapshot` instead: a module is enabled if the
    /// tenant holds the `module.<name>` capability. Kept for source
    /// compatibility with callers that predate per-tenant activation.
    pub module_enabled: Option<bool>,
    /// The owning module of `capability` (the part before the first `.`), or
    /// `None` when the operation is not module-scoped.
    ///
    /// This is what `PolicyAuthz` consults: it looks `module.<module>` up in
    /// the tenant's snapshot capabilities. Supplying the module rather than a
    /// pre-computed boolean keeps the decision in the security layer, which is
    /// the only layer that holds the tenant's grants.
    pub module: Option<&'a str>,
    /// Safe, non-secret ABAC attributes supplied by the domain boundary.
    pub attributes: Option<&'a serde_json::Value>,
}

/// Authorization boundary of the execution engine. Real implementation =
/// kelson-policy ALLOW conjunction; dev/test may inject allow-all (never in prod
/// config).
pub trait AuthorizationPort: Send + Sync {
    fn authorize(&self, ctx: &ExecutionContext, request: &AuthzRequest<'_>) -> AuthzDecision;
}

/// Completion gate for idempotent dispatch (P2 resolution C7).
/// `check` returns `true` when `key` has already completed; `mark_done` records
/// completion only after the operation / every listener succeeded.
pub trait IdempotencyGate: Send + Sync {
    fn check(&self, key: &IdempotencyKey) -> BoxFuture<'_, Result<bool, AppError>>;
    fn mark_done(&self, key: &IdempotencyKey) -> BoxFuture<'_, Result<(), AppError>>;
}

pub use runtime_serving_node::{
    validate_node_transition, RuntimeServingAdmissionAuthority, RuntimeServingAdmissionLease,
    RuntimeServingNodeIdentity, RuntimeServingNodeLedger, RuntimeServingNodeRecord,
    RuntimeServingNodeStatus, RuntimeServingNodeTransition,
};

pub use runtime_serving_fleet::{
    fleet_inventory_sha256, validate_fleet_transition, RuntimeFleetMemberRecord,
    RuntimeFleetMemberStatus, RuntimeFleetMembershipTransition, RuntimeServingFleetAuthority,
    RuntimeServingFleetStatus, KF19_SERVING_PROTOCOL_VERSION,
};

pub use runtime_fleet_trust::{
    RuntimeFleetAttestationChallenge, RuntimeFleetAttestationClock,
    RuntimeFleetExpectedHostIdentityBinding, RuntimeFleetHostAttestationReceipt,
    RuntimeFleetRemoteSigner, RuntimeFleetTrustAdminAction, RuntimeFleetTrustAdminAuthorizer,
    RuntimeFleetTrustAdminContext, RuntimeFleetTrustLedger, RuntimeFleetTrustPolicy,
    RuntimeHostAttestationStatement, RuntimeHostIdentityEvidenceVerifier, RuntimeHostIdentityProof,
    RuntimeNativeHostEvidence, RuntimeNativeHostEvidenceRequest, RuntimeNativeHostEvidenceVerifier,
    RuntimeProviderEvidenceReceipt, RuntimeProviderIdentityStatement, RuntimeVerifiedHostIdentity,
    RuntimeVerifiedNativeHostEvidence, KF20_HOST_ATTESTATION_SCHEMA,
    KF20_MIN_SERVING_PROTOCOL_VERSION, KF20_PROVIDER_IDENTITY_SCHEMA,
    KF21_MAX_CONCURRENT_NATIVE_EVIDENCE, KF21_MAX_NATIVE_EVIDENCE_BYTES,
    KF21_PROVIDER_IDENTITY_SCHEMA, KF21_PROVIDER_VERIFY_TIMEOUT_MS, KF21_REMOTE_SIGN_TIMEOUT_MS,
};

pub use key_agent::{
    validate_hpke_key_lifecycle_command, ArtifactHpkeKeyLifecycleAdmin, ArtifactKeyAgentAudit,
    ArtifactKeyAgentGrantRegistrar, ArtifactKeyAgentReplayLedger,
    ArtifactReleaseCapabilityClaimsV1, HpkeKeyLifecycleCommand, HpkeKeyLifecycleMutation,
    HpkeKeyLifecycleReceipt, KeyAgentAuditEvent, KeyAgentAuditOutcome,
    KeyAgentPeerIdentityResolver, KeyAgentPeerScope, KeyAgentServiceError,
    ResolvedKeyAgentPeerIdentity, KF23_KEY_AGENT_AUDIENCE, KF23_KEY_AGENT_CAPABILITY_SCHEMA,
    KF23_KEY_AGENT_HPKE_SUITE,
};
