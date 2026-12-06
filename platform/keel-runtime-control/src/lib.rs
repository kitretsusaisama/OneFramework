//! The Kelson runtime **control plane** (ADR 0028 / D-90).
//!
//! `harness-tester/ARCHITECTURE-CONTRACT.md` §5 says what must remain separate:
//! the control plane owns *desired release, validation reports, artifact
//! metadata, approvals, rollout state*; the data plane owns request execution
//! and the pinned runtime view. This crate is the first half, and its only edge
//! into the serving side is [`keel_runtime_data_plane::SnapshotCell::publish`]
//! — one compare-and-set swap. It does not touch route tables, registries or
//! graphs (§2 lists that as a forbidden edge), so a half-prepared candidate has
//! no way to reach traffic.
//!
//! Three pieces:
//!
//! - [`candidate`] — preparation and validation reports. Side-effect-free:
//!   preparing a candidate publishes nothing, runs no migration and mutates no
//!   state, and a report that fails to cover every required check is refused
//!   rather than treated as a pass.
//! - [`journal`] — the append-only crash record at
//!   `storage/framework/activation-journal.jsonl`, and the reconciliation rule
//!   that reads it: only an `activated` record creates an expectation, and a boot
//!   that cannot meet it refuses to serve.
//! - [`rollout`] — the G4 report: desired and active digests named separately,
//!   with `converged` reachable only through an explicit readiness acknowledgement.
//!
//! The epoch lives in the journal rather than in a second file, so control
//! intent and crash history cannot fall out of step, and the high-risk policy
//! deadline is pinned per activation on the control side — which keeps the
//! generation digest free of wall-clock input while `RUN-006`'s fail-closed rule
//! stays checkable.
//!
//! Multi-node propagation is deferred (root ADR 0015 "deliberate deferrals");
//! nothing here assumes more than one process, and the report shape already
//! separates the two halves a cluster view needs.

pub mod activation;
pub mod candidate;
pub mod journal;
pub mod rollout;

/// KF19 typed administrative facade for expected fleet membership and retirement.
#[cfg(feature = "fleet-management")]
pub mod fleet_management;

/// KDEF B4: the single-authority bridge from this control plane's [`Activator`]
/// to the canonical `runtime` serving plane. Opt-in migration feature (`legacy-serving-bridge`).
#[cfg(feature = "legacy-serving-bridge")]
pub mod serving_bridge;

/// KF18 cross-host reconciliation, exact artifact materialization and admission leases.
#[cfg(feature = "serving-bridge")]
pub mod distributed_serving;

/// RF12: the signed executable-artifact manifest and handler-byte binding.
#[cfg(all(feature = "fleet-trust-enforcement", feature = "serving-bridge"))]
pub mod executable_manifest;

pub use activation::{ActivationError, Activator};
pub use candidate::{
    Candidate, CandidateError, CheckKind, ControlEpoch, RiskLevel, ValidationCheck,
    ValidationReport, REQUIRED_CHECKS,
};
#[cfg(feature = "fleet-management")]
pub use fleet_management::RuntimeFleetManager;
pub use journal::{
    Journal, JournalError, JournalEvent, JournalLog, JournalRecord, ACTIVATION_JOURNAL_PATH,
    JOURNAL_SCHEMA,
};
pub use rollout::{CandidateDigest, RolloutState, RolloutStatus, SnapshotDigest};
#[cfg(feature = "legacy-serving-bridge")]
pub use serving_bridge::{serving_generation_for_snapshot, BridgeError, ServingBridge};

#[cfg(feature = "serving-bridge")]
pub use distributed_serving::{
    DistributedServingConfig, DistributedServingReconciler, MaterializedRuntimeGeneration,
    RuntimeGenerationArtifactPort, RuntimeServingReadinessProbe, RuntimeServingReadinessReport,
    SingleArtifactPort, StaticReadinessProbe, VerifiedRuntimeArtifact,
};

#[cfg(feature = "fleet-trust-enforcement")]
pub mod fleet_trust;
#[cfg(feature = "fleet-trust-enforcement")]
pub use fleet_trust::{
    host_identity_digest, PinnedProviderIdentityEvidenceVerifier, RuntimeFleetTrustManager,
};

/// KF21 native evidence verification and remote broker-signing orchestration.
#[cfg(feature = "fleet-attestation-broker")]
pub mod fleet_attestation_broker;
#[cfg(feature = "fleet-attestation-broker")]
pub use fleet_attestation_broker::RuntimeFleetAttestationBroker;

/// KF22 TPM 2.0 quote verification and signed attestation-key enrollment.
#[cfg(feature = "fleet-attestation-tpm2")]
pub mod fleet_attestation_tpm2_eventlog;
#[cfg(feature = "fleet-attestation-tpm2")]
pub use fleet_attestation_tpm2_eventlog::{
    validate_pc_client_event_log_payloads, TcgEventLogValidationSummary,
    KF22_TPM2_EVENTLOG_VALIDATOR_ID, KF22_TPM2_MAX_EVENT_COUNT,
};
#[cfg(feature = "fleet-attestation-tpm2")]
pub mod fleet_attestation_tpm2;
#[cfg(all(feature = "encrypted-artifacts", not(target_arch = "wasm32")))]
pub mod hpke_key_agent;
#[cfg(all(feature = "key-agent-server", not(target_arch = "wasm32")))]
pub mod hpke_key_agent_listener;
#[cfg(all(feature = "encrypted-artifacts", not(target_arch = "wasm32")))]
pub mod hpke_key_agent_server;
#[cfg(all(feature = "encrypted-artifacts", not(target_arch = "wasm32")))]
pub mod secure_artifact;
#[cfg(all(feature = "encrypted-artifacts", not(target_arch = "wasm32")))]
pub use hpke_key_agent::{MtlsArtifactHpkeOpener, MtlsArtifactHpkeOpenerConfig};
#[cfg(all(feature = "key-agent-server", not(target_arch = "wasm32")))]
pub use hpke_key_agent_listener::{
    spawn_key_agent_mtls_listener, KeyAgentMtlsListenerConfig, KeyAgentMtlsTlsConfig,
};
#[cfg(all(feature = "encrypted-artifacts", not(target_arch = "wasm32")))]
pub use hpke_key_agent_server::{
    register_and_sign_artifact_release_capability_v1, sign_artifact_release_capability_v1,
    validate_hpke_key_lifecycle_command, ArtifactHpkeKeyLifecycleAdmin,
    ArtifactHpkeRecipientKeyProvider, ArtifactKeyAgentAudit, ArtifactKeyAgentGrantRegistrar,
    ArtifactKeyAgentReplayLedger, ArtifactKeyAgentService, ArtifactReleaseCapabilityClaimsV1,
    AuthenticatedKeyAgentPeer, HpkeKeyLifecycleCommand, HpkeKeyLifecycleMutation,
    HpkeKeyLifecycleReceipt, KeyAgentAuditEvent, KeyAgentAuditOutcome, KeyAgentOpenRequestV1,
    KeyAgentOpenResult, KeyAgentPeerIdentityResolver, KeyAgentPeerScope, KeyAgentServiceError,
    ResolvedKeyAgentPeerIdentity, KF23_KEY_AGENT_AUDIENCE, KF23_KEY_AGENT_CAPABILITY_SCHEMA,
    KF23_KEY_AGENT_DEK_BYTES, KF23_KEY_AGENT_HPKE_SUITE, KF23_KEY_AGENT_SIGNATURE_ROLE,
};
#[cfg(all(feature = "encrypted-artifacts", not(target_arch = "wasm32")))]
pub use secure_artifact::{
    decrypt_verified_artifact_hpke, encrypt_artifact, ArtifactEncryptionManifestV1,
    ArtifactHpkeEnvelope, ArtifactHpkeOpenContext, ArtifactHpkeOpener, ArtifactKeyProvider,
    ArtifactKeyReleaseAuthorizer, ArtifactKeyReleaseGrant, ArtifactKeyReleaseRequest,
    ArtifactReleaseAudit, ArtifactReleaseAuditEvent, ArtifactReleaseAuditOutcome,
    SecureArtifactError, SignedArtifactReleaseCapability, KF23_HPKE_INFO,
};

#[cfg(feature = "fleet-attestation-tpm2")]
pub use fleet_attestation_tpm2::{
    tpm2_host_identity_digest, tpm2_qualifying_data, Tpm2AkEnrollmentEntryV1,
    Tpm2AkEnrollmentManifestV1, Tpm2PcrReferenceManifestV1, Tpm2QuoteEvidenceV2,
    Tpm2ToolsEvidenceVerifier, Tpm2ToolsEvidenceVerifierConfig, KF22_TPM2_ENROLLMENT_ROLE,
    KF22_TPM2_ENROLLMENT_SCHEMA, KF22_TPM2_EVIDENCE_FORMAT, KF22_TPM2_EVIDENCE_SCHEMA,
    KF22_TPM2_ISSUER, KF22_TPM2_MAX_CONCURRENT_QUOTES, KF22_TPM2_MAX_EVENT_LOG_BYTES,
    KF22_TPM2_PCR_REFERENCE_ROLE, KF22_TPM2_PCR_REFERENCE_SCHEMA, KF22_TPM2_PROVIDER_ID,
    KF22_TPM2_VERIFIER_ID,
};
