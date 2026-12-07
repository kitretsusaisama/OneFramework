//! KF18 database-authoritative serving-node reconciler.
//!
//! This component deliberately sits beside the legacy process-local
//! `ServingBridge`; it does not silently reinterpret that bridge's journal as
//! cluster authority. Hosts opt into KF18 by supplying the KF17 authority,
//! durable node/admission stores, a trusted artifact verifier/materializer,
//! and a generation-pinned readiness probe.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use keel_contracts::{
    RuntimeActivationAuthority, RuntimeActivationStatus, RuntimeFleetMemberRecord,
    RuntimeFleetMemberStatus, RuntimeFleetMembershipTransition, RuntimeGenerationRef,
    RuntimeServingAdmissionAuthority, RuntimeServingAdmissionLease, RuntimeServingFleetAuthority,
    RuntimeServingNodeIdentity, RuntimeServingNodeLedger, RuntimeServingNodeRecord,
    RuntimeServingNodeStatus, RuntimeServingNodeTransition, KF19_SERVING_PROTOCOL_VERSION,
};
use keel_foundation::{futures::BoxFuture, AppError};
use keel_runtime_data_plane::RuntimeSnapshot;
use kernel::digest::ContentDigest;
use runtime::generation::{Generation, ResolvedBehaviour};
use runtime::serving::{AdmissionLeaseDeadline, ServingActivation, ServingHandler};
use uuid::Uuid;

#[cfg(feature = "fleet-trust-enforcement")]
use crate::executable_manifest::VerifiedExecutableManifest;

/// Result of fetching and verifying an immutable KF17 generation artifact.
/// `artifact_handle` is an opaque local staging token owned by the port
/// implementation. It must not be a URL or caller-controlled path.
#[derive(Debug, Clone)]
pub struct VerifiedRuntimeArtifact {
    pub target: RuntimeGenerationRef,
    /// Must be computed by the trusted verifier from the actual fetched bundle bytes.
    pub executable_bundle_sha256: String,
    /// Canonical verifier output. KF18 hashes these bytes itself and binds the
    /// report to the exact activation target and executable bundle digest.
    pub canonical_verification_report: Vec<u8>,
    /// Opaque staging token owned by the trusted verifier/materializer.
    pub artifact_handle: String,
    /// RF12: the verified signed executable manifest. When present, its digest is
    /// folded into the generation identity and its handler digests gate every
    /// published handler. `None` is the pre-RF12 path and is only admissible when
    /// the caller has not enabled `fleet-trust-enforcement`.
    #[cfg(feature = "fleet-trust-enforcement")]
    pub verified_manifest: Option<VerifiedExecutableManifest>,
}

impl VerifiedRuntimeArtifact {
    const MAX_REPORT_BYTES: usize = 256 * 1024;

    fn validate_for(&self, expected: &RuntimeGenerationRef) -> Result<String, AppError> {
        self.target.validate()?;
        if &self.target != expected {
            return Err(AppError::conflict(
                "artifact verifier returned a different KF17 generation identity",
            ));
        }
        validate_sha256("executable bundle digest", &self.executable_bundle_sha256)?;
        if self.canonical_verification_report.is_empty()
            || self.canonical_verification_report.len() > Self::MAX_REPORT_BYTES
        {
            return Err(AppError::validation(
                "canonical artifact verification report must be 1..262144 bytes",
            ));
        }
        if self.artifact_handle.is_empty()
            || self.artifact_handle.len() > 512
            || self.artifact_handle.bytes().any(|b| b.is_ascii_control())
        {
            return Err(AppError::validation(
                "artifact materializer returned an invalid opaque staging handle",
            ));
        }
        let mut preimage = Vec::with_capacity(128 + self.canonical_verification_report.len());
        preimage.extend_from_slice(b"kelson-artifact-verification/v1\0");
        preimage.extend_from_slice(&expected.generation.to_be_bytes());
        preimage.extend_from_slice(expected.sha256.as_bytes());
        preimage.extend_from_slice(self.executable_bundle_sha256.as_bytes());
        preimage.extend_from_slice(&self.canonical_verification_report);
        Ok(ContentDigest::of_bytes(&preimage).to_hex())
    }
}

/// A runtime bundle ready for exact publication. The artifact port must build
/// this only from a `VerifiedRuntimeArtifact`; it must hash the actual runtime
/// snapshot and executable bytes, not trust metadata copied from a manifest.
pub struct MaterializedRuntimeGeneration {
    /// Canonical snapshot returned by the trusted artifact materializer.
    /// KF18 validates and hashes this value itself; a caller-supplied digest is
    /// deliberately not accepted as evidence.
    pub snapshot: RuntimeSnapshot,
    /// The resolved behaviour and handler table must be deterministically
    /// derived from `snapshot` and the verified executable bundle.
    pub behaviour: ResolvedBehaviour,
    pub handlers: HashMap<String, ServingHandler>,
    /// RF12: SHA-256 of each handler's actual executable bytes, computed by the
    /// materializer. This is what the signed manifest is checked against — the
    /// handler table plus its digests are the materializer's claim about code.
    #[cfg(feature = "fleet-trust-enforcement")]
    pub handler_digests: HashMap<String, String>,
}

/// Host-provided artifact boundary. A production implementation must use the
/// immutable content address, bounded fetch/decompression, trusted signature
/// verification, signer revocation/anti-replay checks, ABI/schema policy and
/// actual byte hashing before returning `VerifiedRuntimeArtifact`.
pub trait RuntimeGenerationArtifactPort: Send + Sync {
    fn fetch_and_verify<'a>(
        &'a self,
        target: &'a RuntimeGenerationRef,
    ) -> BoxFuture<'a, Result<VerifiedRuntimeArtifact, AppError>>;

    fn materialize<'a>(
        &'a self,
        artifact: VerifiedRuntimeArtifact,
    ) -> BoxFuture<'a, Result<MaterializedRuntimeGeneration, AppError>>;
}

/// The readiness probe must pin the supplied serving generation ID and return
/// a SHA-256 digest of its canonical probe report. It must not probe a mutable
/// "current" pointer that can drift to another generation mid-run.
#[derive(Debug, Clone)]
pub struct RuntimeServingReadinessReport {
    pub target: RuntimeGenerationRef,
    pub activation_id: Uuid,
    pub serving_generation_id: kernel::identity::GenerationId,
    /// Canonical, bounded report bytes. KF18 computes the digest over these
    /// bytes and all identity fields; the probe cannot supply its own digest.
    pub canonical_report: Vec<u8>,
}

impl RuntimeServingReadinessReport {
    const MAX_BYTES: usize = 256 * 1024;

    fn digest_for(
        &self,
        target: &RuntimeGenerationRef,
        activation_id: Uuid,
        serving_generation_id: kernel::identity::GenerationId,
    ) -> Result<String, AppError> {
        if &self.target != target
            || self.activation_id != activation_id
            || self.serving_generation_id != serving_generation_id
        {
            return Err(AppError::conflict(
                "readiness report is not bound to the exact KF17 activation and serving generation",
            ));
        }
        if self.canonical_report.is_empty() || self.canonical_report.len() > Self::MAX_BYTES {
            return Err(AppError::validation(
                "canonical readiness report must be 1..262144 bytes",
            ));
        }
        let mut preimage = Vec::with_capacity(128 + self.canonical_report.len());
        preimage.extend_from_slice(b"kelson-serving-readiness/v1\0");
        preimage.extend_from_slice(&target.generation.to_be_bytes());
        preimage.extend_from_slice(target.sha256.as_bytes());
        preimage.extend_from_slice(activation_id.as_bytes());
        preimage.extend_from_slice(serving_generation_id.as_bytes());
        preimage.extend_from_slice(&self.canonical_report);
        Ok(ContentDigest::of_bytes(&preimage).to_hex())
    }
}

/// The probe must pin the supplied serving generation and return canonical
/// evidence for that exact generation. It cannot authorize admission by
/// returning a boolean or a caller-computed digest.
pub trait RuntimeServingReadinessProbe: Send + Sync {
    fn probe<'a>(
        &'a self,
        target: &'a RuntimeGenerationRef,
        activation_id: Uuid,
        serving_generation_id: kernel::identity::GenerationId,
    ) -> BoxFuture<'a, Result<RuntimeServingReadinessReport, AppError>>;
}

#[derive(Debug, Clone)]
pub struct DistributedServingConfig {
    pub admission_lease_ttl: Duration,
    /// Must cover the combined worst-case duration of the DB lease operation
    /// plus the durable node `serving` acknowledgement (and, on renewal, the
    /// renewal RPC), as enforced by host-side database client deadlines.
    pub admission_rpc_budget: Duration,
    /// Must equal or exceed the actual ServingPlane per-request timeout.
    pub request_timeout: Duration,
    pub admission_safety_margin: Duration,
    pub max_clock_skew: Duration,
}

impl DistributedServingConfig {
    pub fn validate(&self) -> Result<(), AppError> {
        let ttl_ms = self.admission_lease_ttl.as_millis();
        if !(1_000..=60_000).contains(&ttl_ms) {
            return Err(AppError::validation(
                "KF18 admission lease TTL must be between 1 and 60 seconds",
            ));
        }
        let reserve = self
            .admission_rpc_budget
            .checked_add(self.request_timeout)
            .and_then(|v| v.checked_add(self.max_clock_skew))
            .and_then(|v| v.checked_add(self.admission_safety_margin))
            .ok_or_else(|| AppError::validation("KF18 admission deadline reserve overflow"))?;
        if reserve >= self.admission_lease_ttl {
            return Err(AppError::validation("KF18 admission lease TTL must exceed combined DB RPC budget + request timeout + database clock-skew bound + safety margin"));
        }
        if self.request_timeout.is_zero() {
            return Err(AppError::validation(
                "KF18 request timeout must be greater than zero",
            ));
        }
        if self.admission_rpc_budget.is_zero() {
            return Err(AppError::validation(
                "KF18 admission RPC budget must be greater than zero",
            ));
        }
        if self.admission_safety_margin.is_zero() {
            return Err(AppError::validation(
                "KF18 admission safety margin must be greater than zero",
            ));
        }
        if self.max_clock_skew.is_zero() {
            return Err(AppError::validation(
                "KF18 maximum database/host clock skew must be greater than zero",
            ));
        }
        Ok(())
    }
}

/// Cross-host serving reconciler. Ingress starts blocked and is reopened only
/// after the exact authority head is materialized, published, probed, durably
/// acknowledged Ready, and granted a database admission lease.
pub struct DistributedServingReconciler {
    authority_key: String,
    node_id: String,
    node_incarnation_id: Uuid,
    authority: Arc<dyn RuntimeActivationAuthority>,
    nodes: Arc<dyn RuntimeServingNodeLedger>,
    admission: Arc<dyn RuntimeServingAdmissionAuthority>,
    fleet: Arc<dyn RuntimeServingFleetAuthority>,
    artifacts: Arc<dyn RuntimeGenerationArtifactPort>,
    readiness: Arc<dyn RuntimeServingReadinessProbe>,
    serving: Box<dyn ServingActivation>,
    config: DistributedServingConfig,
    local_lease: Option<RuntimeServingAdmissionLease>,
    local_lease_deadline: Option<AdmissionLeaseDeadline>,
    /// Exact serving-plane content identity last published by this process.
    /// Sequence equality alone is insufficient because manifest and runtime
    /// materialization digests belong to different identity domains.
    local_serving_generation_id: Option<kernel::identity::GenerationId>,
}

impl DistributedServingReconciler {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        authority_key: String,
        node_id: String,
        node_incarnation_id: Uuid,
        authority: Arc<dyn RuntimeActivationAuthority>,
        nodes: Arc<dyn RuntimeServingNodeLedger>,
        admission: Arc<dyn RuntimeServingAdmissionAuthority>,
        fleet: Arc<dyn RuntimeServingFleetAuthority>,
        artifacts: Arc<dyn RuntimeGenerationArtifactPort>,
        readiness: Arc<dyn RuntimeServingReadinessProbe>,
        serving: Box<dyn ServingActivation>,
        config: DistributedServingConfig,
    ) -> Result<Self, AppError> {
        keel_contracts::validate_authority_key(&authority_key)?;
        if node_id.is_empty()
            || node_id.len() > 128
            || !node_id.is_ascii()
            || node_id.bytes().any(|b| b.is_ascii_control() || b == b' ')
        {
            return Err(AppError::validation(
                "KF18 node id must be 1..128 printable non-space ASCII bytes",
            ));
        }
        if node_incarnation_id.is_nil() {
            return Err(AppError::validation(
                "KF18 node incarnation id must not be nil",
            ));
        }
        config.validate()?;
        if config.request_timeout != serving.request_timeout() {
            return Err(AppError::validation(
                "KF18 request_timeout must exactly match the ServingPlane-enforced request timeout",
            ));
        }
        serving.set_admission_blocked(true);
        Ok(Self {
            authority_key,
            node_id,
            node_incarnation_id,
            authority,
            nodes,
            admission,
            fleet,
            artifacts,
            readiness,
            serving,
            config,
            local_lease: None,
            local_lease_deadline: None,
            local_serving_generation_id: None,
        })
    }

    fn identity(
        &self,
        state: &keel_contracts::RuntimeActivationState,
    ) -> Result<RuntimeServingNodeIdentity, AppError> {
        let generation = state.active.clone().ok_or_else(|| {
            AppError::conflict("KF17 authority has no committed active generation")
        })?;
        let activation_id = state.active_activation_id.ok_or_else(|| {
            AppError::persistence("KF17 active generation is missing its activation id")
        })?;
        let identity = RuntimeServingNodeIdentity {
            authority_key: self.authority_key.clone(),
            node_id: self.node_id.clone(),
            node_incarnation_id: self.node_incarnation_id,
            activation_id,
            authority_event_sequence: state.event_sequence,
            fencing_epoch: state.fencing_epoch,
            generation,
        };
        identity.validate()?;
        Ok(identity)
    }

    async fn transition(
        &self,
        identity: RuntimeServingNodeIdentity,
        current: Option<&RuntimeServingNodeRecord>,
        next_status: RuntimeServingNodeStatus,
        runtime_snapshot_sha256: Option<String>,
        executable_bundle_sha256: Option<String>,
        verification_report_sha256: Option<String>,
        readiness_report_sha256: Option<String>,
        failure_code: Option<String>,
    ) -> Result<RuntimeServingNodeRecord, AppError> {
        let transition = RuntimeServingNodeTransition {
            identity,
            operation_id: Uuid::new_v4(),
            expected_state_sequence: current.map(|record| record.state_sequence),
            next_status,
            runtime_snapshot_sha256,
            executable_bundle_sha256,
            verification_report_sha256,
            readiness_report_sha256,
            failure_code,
        };
        self.nodes.transition(transition).await
    }

    async fn prepare_fleet_enrollment(&self) -> Result<(), AppError> {
        let member = self
            .fleet
            .read_member(&self.authority_key, &self.node_id)
            .await?
            .ok_or_else(|| {
                AppError::denied(
                    "KF19 serving node is absent from the authoritative expected-node inventory",
                )
            })?;
        if member.protocol_version < KF19_SERVING_PROTOCOL_VERSION
            || member.capabilities_sha256.is_none()
            || member.node_incarnation_id != Some(self.node_incarnation_id)
        {
            return Err(AppError::denied("KF19 fleet record does not authorize this process incarnation and capability profile"));
        }
        match member.status {
            RuntimeFleetMemberStatus::Enrolled | RuntimeFleetMemberStatus::Serving => Ok(()),
            RuntimeFleetMemberStatus::Drained => Err(AppError::denied(
                "KF19 drained members require an explicit fleet-authority re-enrollment; serving reconciliation cannot undo an operator drain",
            )),
            _ => Err(AppError::denied("KF19 fleet member must be administratively enrolled before serving")),
        }
    }

    async fn ensure_fleet_serving(&self) -> Result<(), AppError> {
        let member = self
            .fleet
            .read_member(&self.authority_key, &self.node_id)
            .await?
            .ok_or_else(|| {
                AppError::denied(
                    "KF19 serving node is absent from the authoritative expected-node inventory",
                )
            })?;
        if member.node_incarnation_id != Some(self.node_incarnation_id)
            || member.protocol_version < KF19_SERVING_PROTOCOL_VERSION
            || member.capabilities_sha256.is_none()
        {
            return Err(AppError::denied("KF19 fleet enrollment does not match this process incarnation, protocol and capabilities"));
        }
        match member.status {
            RuntimeFleetMemberStatus::Serving => Ok(()),
            RuntimeFleetMemberStatus::Enrolled => {
                let transition = RuntimeFleetMembershipTransition {
                    authority_key: self.authority_key.clone(),
                    node_id: self.node_id.clone(),
                    operation_id: Uuid::new_v4(),
                    expected_membership_epoch: Some(member.membership_epoch),
                    next_status: RuntimeFleetMemberStatus::Serving,
                    node_incarnation_id: Some(self.node_incarnation_id),
                    protocol_version: member.protocol_version,
                    capabilities_sha256: member.capabilities_sha256.clone(),
                    failure_code: None,
                };
                self.fleet.transition(transition).await?;
                Ok(())
            }
            _ => Err(AppError::denied(
                "KF19 fleet member is not in an admission-eligible lifecycle state",
            )),
        }
    }

    async fn transition_fleet(
        &self,
        member: &RuntimeFleetMemberRecord,
        status: RuntimeFleetMemberStatus,
    ) -> Result<RuntimeFleetMemberRecord, AppError> {
        let transition = RuntimeFleetMembershipTransition {
            authority_key: self.authority_key.clone(),
            node_id: self.node_id.clone(),
            operation_id: Uuid::new_v4(),
            expected_membership_epoch: Some(member.membership_epoch),
            next_status: status,
            node_incarnation_id: member.node_incarnation_id,
            protocol_version: member.protocol_version,
            capabilities_sha256: member.capabilities_sha256.clone(),
            failure_code: None,
        };
        self.fleet.transition(transition).await
    }

    /// Reconcile the local serving plane to the current KF17 committed head.
    /// A prepared intent is not a serving target. An already-admitted incumbent
    /// may continue only until its conservative local lease deadline expires.
    pub async fn reconcile(&mut self) -> Result<u64, AppError> {
        let state = match self.authority.read(&self.authority_key).await {
            Ok(Some(state)) => state,
            Ok(None) => {
                self.serving.set_admission_blocked(true);
                return Err(AppError::conflict(
                    "KF18 authority head has not been bootstrapped",
                ));
            }
            Err(error) => {
                // Preserve only the previously granted bounded lease. No new
                // lease is inferred from cached local state during DB failure.
                if self.local_lease.is_none() {
                    self.serving.set_admission_blocked(true);
                }
                return Err(error);
            }
        };
        if state.pending.is_some() || state.status == RuntimeActivationStatus::Prepared {
            let incumbent_lease_valid = self.local_lease.is_some()
                && self
                    .local_lease_deadline
                    .as_ref()
                    .is_some_and(|deadline| !deadline.is_expired());
            if !incumbent_lease_valid {
                self.serving.set_admission_blocked(true);
            }
            return Err(AppError::conflict("KF17 has a prepared activation; the incumbent may serve only until its existing bounded lease expires"));
        }
        if state.status != RuntimeActivationStatus::Active {
            self.serving.set_admission_blocked(true);
            return Err(AppError::conflict(
                "KF18 serving requires a committed active KF17 generation",
            ));
        }
        if let Err(error) = self.prepare_fleet_enrollment().await {
            self.serving.set_admission_blocked(true);
            return Err(error);
        }
        if let Err(error) = self
            .fleet
            .assert_node_eligible(&self.authority_key, &self.node_id, self.node_incarnation_id)
            .await
        {
            self.serving.set_admission_blocked(true);
            return Err(error);
        }
        let mut identity = match self.identity(&state) {
            Ok(identity) => identity,
            Err(error) => {
                // A malformed or incomplete authority head is never a reason
                // to keep serving on a cached identity.
                self.serving.set_admission_blocked(true);
                return Err(error);
            }
        };
        // A rejected/abandoned prepared intent can advance KF17's global event
        // sequence/fencing epoch without changing its active activation. Keep
        // the node's original activation identity in that case; admission
        // renewal separately verifies that the exact activation remains active
        // and no newer intent is pending.
        let mut current = self.nodes.read(&self.authority_key, &self.node_id).await?;
        if let Some(previous) = current.as_ref() {
            if previous.identity.node_incarnation_id == self.node_incarnation_id
                && previous.identity.activation_id == identity.activation_id
                && previous.identity.generation == identity.generation
            {
                identity = previous.identity.clone();
            }
        }
        if self
            .local_lease
            .as_ref()
            .is_some_and(|lease| lease.identity == identity)
            && self
                .local_lease_deadline
                .as_ref()
                .is_some_and(|deadline| !deadline.is_expired())
            && self.serving.current_generation() == identity.generation.generation
            && self.local_serving_generation_id == Some(self.serving.current_generation_id())
        {
            return Ok(identity.generation.generation);
        }
        // No node is admitted while artifact verification, publication,
        // readiness, or lease acquisition is in progress.
        self.serving.set_admission_blocked(true);

        if let Some(previous) = current.clone() {
            if previous.identity != identity {
                // Preserve explicit supersession evidence before replacing the
                // prior activation. A same-activation process/authority epoch
                // rollover is not a supersession.
                if previous.identity.activation_id != identity.activation_id
                    && previous.status != RuntimeServingNodeStatus::Superseded
                {
                    current = Some(
                        self.transition(
                            previous.identity.clone(),
                            Some(&previous),
                            RuntimeServingNodeStatus::Superseded,
                            None,
                            None,
                            None,
                            None,
                            None,
                        )
                        .await?,
                    );
                }
                let observed = self
                    .transition(
                        identity.clone(),
                        current.as_ref(),
                        RuntimeServingNodeStatus::Observed,
                        None,
                        None,
                        None,
                        None,
                        None,
                    )
                    .await?;
                current = Some(observed);
                self.local_lease = None;
                self.local_lease_deadline = None;
                self.local_serving_generation_id = None;
            }
        } else {
            current = Some(
                self.transition(
                    identity.clone(),
                    None,
                    RuntimeServingNodeStatus::Observed,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
                .await?,
            );
        }

        let mut record = current
            .ok_or_else(|| AppError::persistence("KF18 failed to create node observation"))?;
        if record.identity != identity {
            self.serving.set_admission_blocked(true);
            return Err(AppError::conflict(
                "KF18 node projection is tied to a different activation or process incarnation",
            ));
        }
        if matches!(
            record.status,
            RuntimeServingNodeStatus::Failed | RuntimeServingNodeStatus::Superseded
        ) {
            self.serving.set_admission_blocked(true);
            return Err(AppError::conflict("KF18 node record is terminal for this activation; publish a new generation to retry"));
        }
        if record.status == RuntimeServingNodeStatus::Serving && !self.is_locally_leased() {
            // A durable Serving acknowledgement from a prior lease is not a
            // current health check. Rehydrate, publish/read back, and probe
            // again before reacquiring a lease after expiry or drain.
            record = self
                .transition(
                    identity.clone(),
                    Some(&record),
                    RuntimeServingNodeStatus::Uncertain,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
                .await?;
        }

        if matches!(
            record.status,
            RuntimeServingNodeStatus::Observed | RuntimeServingNodeStatus::Uncertain
        ) {
            record = self
                .transition(
                    identity.clone(),
                    Some(&record),
                    RuntimeServingNodeStatus::Fetching,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
                .await?;
        }

        let (verified, verification_report_sha256) =
            match self.artifacts.fetch_and_verify(&identity.generation).await {
                Ok(artifact) => match artifact.validate_for(&identity.generation) {
                    Ok(report_digest) => (artifact, report_digest),
                    Err(error) => {
                        // The verifier returned a malformed, mismatched or
                        // incomplete result. This is deterministic contract
                        // failure, not a transient fetch outage; quarantine this
                        // node/activation instead of retrying it as uncertain.
                        let _ = self
                            .transition(
                                identity.clone(),
                                Some(&record),
                                RuntimeServingNodeStatus::Failed,
                                None,
                                None,
                                None,
                                None,
                                Some("artifact_verification_contract_invalid".into()),
                            )
                            .await;
                        self.serving.set_admission_blocked(true);
                        return Err(error);
                    }
                },
                Err(error) => {
                    let _ = self
                        .transition(
                            identity.clone(),
                            Some(&record),
                            RuntimeServingNodeStatus::Uncertain,
                            None,
                            None,
                            None,
                            None,
                            None,
                        )
                        .await;
                    self.serving.set_admission_blocked(true);
                    return Err(error);
                }
            };
        if record.status == RuntimeServingNodeStatus::Fetching {
            record = self
                .transition(
                    identity.clone(),
                    Some(&record),
                    RuntimeServingNodeStatus::Verified,
                    None,
                    Some(verified.executable_bundle_sha256.clone()),
                    Some(verification_report_sha256.clone()),
                    None,
                    None,
                )
                .await?;
        }

        let materialized = match self.artifacts.materialize(verified.clone()).await {
            Ok(value) => value,
            Err(error) => {
                let _ = self
                    .transition(
                        identity.clone(),
                        Some(&record),
                        RuntimeServingNodeStatus::Uncertain,
                        None,
                        None,
                        None,
                        None,
                        None,
                    )
                    .await;
                self.serving.set_admission_blocked(true);
                return Err(error);
            }
        };
        if let Err(error) = materialized.snapshot.validate().map_err(|error| {
            AppError::validation(format!("materialized runtime snapshot is invalid: {error}"))
        }) {
            let _ = self
                .transition(
                    identity.clone(),
                    Some(&record),
                    RuntimeServingNodeStatus::Failed,
                    None,
                    None,
                    None,
                    None,
                    Some("invalid_runtime_snapshot".into()),
                )
                .await;
            self.serving.set_admission_blocked(true);
            return Err(error);
        }
        if materialized.snapshot.generation.value() != identity.generation.generation {
            let _ = self
                .transition(
                    identity.clone(),
                    Some(&record),
                    RuntimeServingNodeStatus::Failed,
                    None,
                    None,
                    None,
                    None,
                    Some("snapshot_generation_mismatch".into()),
                )
                .await;
            self.serving.set_admission_blocked(true);
            return Err(AppError::conflict("materialized runtime snapshot generation does not match the committed KF17 generation"));
        }
        let runtime_snapshot_sha256 = materialized.snapshot.hash().as_hex().to_string();
        // A retry for the same committed immutable artifact must reproduce the
        // same executable and runtime snapshot identities. A materializer that
        // changes bytes under an unchanged manifest is an identity violation,
        // not a legitimate rebuild or a fresh readiness opportunity.
        let identity_changed_on_retry = record
            .runtime_snapshot_sha256
            .as_ref()
            .is_some_and(|previous| previous != &runtime_snapshot_sha256)
            || record
                .executable_bundle_sha256
                .as_ref()
                .is_some_and(|previous| previous != &verified.executable_bundle_sha256);
        if identity_changed_on_retry {
            let _ = self
                .transition(
                    identity.clone(),
                    Some(&record),
                    RuntimeServingNodeStatus::Failed,
                    None,
                    None,
                    None,
                    None,
                    Some("artifact_identity_changed_on_retry".into()),
                )
                .await;
            self.serving.set_admission_blocked(true);
            return Err(AppError::conflict(
                "KF18 artifact identity changed across retries for the same committed generation",
            ));
        }
        // RF12: the manifest's handler digests gate the actual handler table. This
        // runs before the generation is built, so a handler whose bytes differ
        // from the signed claim is refused while admission is still closed; it
        // never reaches `publish_with_handlers`.
        #[cfg(feature = "fleet-trust-enforcement")]
        if let Some(manifest) = verified.verified_manifest.as_ref() {
            let produced: Vec<(&str, &str)> = materialized
                .handlers
                .keys()
                .map(|id| {
                    (
                        id.as_str(),
                        materialized
                            .handler_digests
                            .get(id)
                            .map(String::as_str)
                            .unwrap_or(""),
                    )
                })
                .collect();
            if let Err(error) = manifest.admit_handlers(produced) {
                let _ = self
                    .transition(
                        identity.clone(),
                        Some(&record),
                        RuntimeServingNodeStatus::Failed,
                        None,
                        None,
                        None,
                        None,
                        Some("executable_manifest_handler_mismatch".into()),
                    )
                    .await;
                self.serving.set_admission_blocked(true);
                return Err(error);
            }
        }

        // RF12: when a signed executable manifest was verified, its digest joins
        // the binding, so a generation ID can only be produced for bytes that
        // matched a signed claim. Without a manifest the preimage is byte-identical
        // to the pre-RF12 form, so existing activation records stay reproducible.
        #[cfg(feature = "fleet-trust-enforcement")]
        let manifest_digest = verified
            .verified_manifest
            .as_ref()
            .map(VerifiedExecutableManifest::digest);
        #[cfg(not(feature = "fleet-trust-enforcement"))]
        let manifest_digest: Option<&str> = None;

        let generation = Generation::from_content_digest(
            identity.generation.generation,
            format!("KF18 activation {}", identity.activation_id),
            ContentDigest::of_bytes(
                materialization_binding(
                    &identity.generation.sha256,
                    &runtime_snapshot_sha256,
                    &verified.executable_bundle_sha256,
                    manifest_digest,
                )
                .as_bytes(),
            ),
        )
        .with_behaviour(materialized.behaviour);

        if matches!(
            record.status,
            RuntimeServingNodeStatus::Verified | RuntimeServingNodeStatus::Uncertain
        ) {
            record = self
                .transition(
                    identity.clone(),
                    Some(&record),
                    RuntimeServingNodeStatus::Materialized,
                    Some(runtime_snapshot_sha256.clone()),
                    Some(verified.executable_bundle_sha256.clone()),
                    Some(verification_report_sha256.clone()),
                    None,
                    None,
                )
                .await?;
        }

        let current_sequence = self.serving.current_generation();
        let current_id = self.serving.current_generation_id();
        if current_sequence == generation.sequence && current_id == generation.id {
            // Ambiguous publication acknowledgement: read back exact content identity.
        } else if current_sequence < generation.sequence {
            if let Err(error) = self
                .serving
                .publish_with_handlers(generation.clone(), materialized.handlers)
            {
                if self.serving.current_generation() != generation.sequence
                    || self.serving.current_generation_id() != generation.id
                {
                    let _ = self
                        .transition(
                            identity.clone(),
                            Some(&record),
                            RuntimeServingNodeStatus::Uncertain,
                            None,
                            None,
                            None,
                            None,
                            None,
                        )
                        .await;
                    self.serving.set_admission_blocked(true);
                    return Err(error.into());
                }
            }
        } else {
            self.serving.set_admission_blocked(true);
            return Err(AppError::conflict(
                "local serving plane is ahead of the authoritative KF17 generation",
            ));
        }
        if self.serving.current_generation() != generation.sequence
            || self.serving.current_generation_id() != generation.id
        {
            self.serving.set_admission_blocked(true);
            return Err(AppError::conflict(
                "published serving identity does not match the verified KF18 materialization",
            ));
        }

        if matches!(
            record.status,
            RuntimeServingNodeStatus::Materialized | RuntimeServingNodeStatus::Uncertain
        ) {
            record = self
                .transition(
                    identity.clone(),
                    Some(&record),
                    RuntimeServingNodeStatus::Published,
                    Some(runtime_snapshot_sha256.clone()),
                    Some(verified.executable_bundle_sha256.clone()),
                    Some(verification_report_sha256.clone()),
                    None,
                    None,
                )
                .await?;
        }
        if record.status == RuntimeServingNodeStatus::Published {
            record = self
                .transition(
                    identity.clone(),
                    Some(&record),
                    RuntimeServingNodeStatus::Probing,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
                .await?;
        }

        if matches!(
            record.status,
            RuntimeServingNodeStatus::Probing | RuntimeServingNodeStatus::Uncertain
        ) {
            let report = match self
                .readiness
                .probe(&identity.generation, identity.activation_id, generation.id)
                .await
            {
                Ok(report) => report,
                Err(error) => {
                    let _ = self
                        .transition(
                            identity.clone(),
                            Some(&record),
                            RuntimeServingNodeStatus::Uncertain,
                            None,
                            None,
                            None,
                            None,
                            None,
                        )
                        .await;
                    self.serving.set_admission_blocked(true);
                    return Err(error);
                }
            };
            let report_digest = match report.digest_for(
                &identity.generation,
                identity.activation_id,
                generation.id,
            ) {
                Ok(digest) => digest,
                Err(error) => {
                    let _ = self
                        .transition(
                            identity.clone(),
                            Some(&record),
                            RuntimeServingNodeStatus::Failed,
                            None,
                            None,
                            None,
                            None,
                            Some("invalid_readiness_evidence".into()),
                        )
                        .await;
                    self.serving.set_admission_blocked(true);
                    return Err(error);
                }
            };
            record = self
                .transition(
                    identity.clone(),
                    Some(&record),
                    RuntimeServingNodeStatus::Ready,
                    Some(runtime_snapshot_sha256.clone()),
                    Some(verified.executable_bundle_sha256.clone()),
                    Some(verification_report_sha256.clone()),
                    Some(report_digest),
                    None,
                )
                .await?;
        }
        if !matches!(
            record.status,
            RuntimeServingNodeStatus::Ready | RuntimeServingNodeStatus::Serving
        ) {
            self.serving.set_admission_blocked(true);
            return Err(AppError::conflict(
                "KF18 node has not reached durable ready state",
            ));
        }

        self.acquire_and_open(identity, record, generation.id).await
    }

    async fn acquire_and_open(
        &mut self,
        identity: RuntimeServingNodeIdentity,
        record: RuntimeServingNodeRecord,
        serving_generation_id: kernel::identity::GenerationId,
    ) -> Result<u64, AppError> {
        let ttl_ms = u64::try_from(self.config.admission_lease_ttl.as_millis())
            .map_err(|_| AppError::validation("admission lease TTL exceeds u64 milliseconds"))?;
        let lease = RuntimeServingAdmissionLease {
            identity: identity.clone(),
            // Deterministic per activation + node incarnation. If the DB commit
            // succeeds but its acknowledgement is lost, the next reconciliation
            // retries the exact same lease identity instead of conflicting with
            // an orphaned live row until TTL expiry.
            lease_id: admission_lease_id(&identity),
            ttl_millis: ttl_ms,
        };
        // Anchor before the DB operation. The configured RPC budget covers the
        // complete acquire + durable Serving acknowledgement sequence. If either
        // the RPC sequence or host pauses beyond that budget, the deadline check
        // below prevents opening ingress.
        let deadline = AdmissionLeaseDeadline::from_ttl_before_rpc(
            self.config.admission_lease_ttl,
            self.config.admission_rpc_budget,
            self.config.request_timeout,
            self.config.admission_safety_margin,
            self.config.max_clock_skew,
        )?;
        if let Err(error) = self.admission.acquire(lease.clone()).await {
            self.serving.set_admission_blocked(true);
            return Err(error);
        }
        let mut current = record;
        if current.status == RuntimeServingNodeStatus::Ready {
            current = match self
                .transition(
                    identity.clone(),
                    Some(&current),
                    RuntimeServingNodeStatus::Serving,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
                .await
            {
                Ok(record) => record,
                Err(error) => {
                    let _ = self
                        .admission
                        .release(
                            &identity.authority_key,
                            &identity.node_id,
                            identity.node_incarnation_id,
                            lease.lease_id,
                        )
                        .await;
                    self.serving.set_admission_blocked(true);
                    return Err(error);
                }
            };
        }
        if current.status != RuntimeServingNodeStatus::Serving {
            let _ = self
                .admission
                .release(
                    &identity.authority_key,
                    &identity.node_id,
                    identity.node_incarnation_id,
                    lease.lease_id,
                )
                .await;
            self.serving.set_admission_blocked(true);
            return Err(AppError::conflict(
                "KF18 serving admission requires a durable serving acknowledgement",
            ));
        }
        if let Err(error) = self.ensure_fleet_serving().await {
            let _ = self
                .admission
                .release(
                    &identity.authority_key,
                    &identity.node_id,
                    identity.node_incarnation_id,
                    lease.lease_id,
                )
                .await;
            self.serving.set_admission_blocked(true);
            return Err(error);
        }
        // The reserved RPC budget covers the complete pre-open sequence:
        // acquiring the DB lease and durably acknowledging `serving`. If that
        // combined work overruns the budget, do not open ingress on a stale
        // local estimate; release the lease and let the next reconciliation retry.
        if deadline.is_expired() {
            let _ = self
                .admission
                .release(
                    &identity.authority_key,
                    &identity.node_id,
                    identity.node_incarnation_id,
                    lease.lease_id,
                )
                .await;
            self.serving.set_admission_blocked(true);
            self.local_lease = None;
            self.local_lease_deadline = None;
            self.local_serving_generation_id = None;
            return Err(AppError::conflict("KF18 pre-open lease acquisition and serving acknowledgement exceeded the conservative admission deadline"));
        }
        self.serving.set_admission_lease_deadline(deadline.clone());
        self.local_lease = Some(lease);
        self.local_lease_deadline = Some(deadline);
        self.local_serving_generation_id = Some(serving_generation_id);
        self.serving.set_admission_blocked(false);
        Ok(identity.generation.generation)
    }

    /// Renew the current node's short admission lease. Call on a cadence that
    /// leaves at least RPC budget + request timeout + safety margin before the
    /// old deadline. A rejected/ambiguous renewal closes ingress immediately.
    ///
    /// Every failure path here closes ingress and drops the local lease. That
    /// is not cosmetic: this method is the only place a *successful* renewal
    /// extends the local deadline, so a renewal that did not happen must not
    /// leave ingress open on an estimate the store no longer backs. The fleet
    /// read can fail with `?` — it is folded into the same fail-closed handling
    /// rather than returning early, because an unread fleet is exactly an
    /// unknown-authority case.
    pub async fn renew_admission_lease(&mut self) -> Result<(), AppError> {
        let lease = self
            .local_lease
            .clone()
            .ok_or_else(|| AppError::conflict("node has no local admission lease to renew"))?;
        let fail_closed = |reconciler: &mut Self| {
            reconciler.serving.set_admission_blocked(true);
            reconciler.local_lease = None;
            reconciler.local_lease_deadline = None;
            reconciler.local_serving_generation_id = None;
        };
        let member = match self
            .fleet
            .read_member(&self.authority_key, &self.node_id)
            .await
        {
            Ok(Some(member)) => member,
            Ok(None) => {
                fail_closed(self);
                return Err(AppError::denied(
                    "KF19 serving member disappeared from fleet inventory",
                ));
            }
            Err(error) => {
                fail_closed(self);
                return Err(error);
            }
        };
        if member.status != RuntimeFleetMemberStatus::Serving
            || member.node_incarnation_id != Some(self.node_incarnation_id)
            || member.protocol_version < KF19_SERVING_PROTOCOL_VERSION
        {
            fail_closed(self);
            return Err(AppError::denied(
                "KF19 fleet membership no longer authorizes serving lease renewal",
            ));
        }
        let deadline = match AdmissionLeaseDeadline::from_ttl_before_rpc(
            self.config.admission_lease_ttl,
            self.config.admission_rpc_budget,
            self.config.request_timeout,
            self.config.admission_safety_margin,
            self.config.max_clock_skew,
        ) {
            Ok(deadline) => deadline,
            Err(error) => {
                fail_closed(self);
                // The serving plane yields `kernel::AppError`; this reconciler
                // speaks `keel_foundation::AppError`. The `From` impl carries
                // the public message without copying kernel diagnostics.
                return Err(error.into());
            }
        };
        if let Err(error) = self.admission.renew(lease.clone()).await {
            self.serving.set_admission_blocked(true);
            self.local_lease = None;
            self.local_lease_deadline = None;
            self.local_serving_generation_id = None;
            return Err(error);
        }
        if deadline.is_expired() {
            self.serving.set_admission_blocked(true);
            let _ = self
                .admission
                .release(
                    &lease.identity.authority_key,
                    &lease.identity.node_id,
                    lease.identity.node_incarnation_id,
                    lease.lease_id,
                )
                .await;
            self.local_lease = None;
            self.local_lease_deadline = None;
            self.local_serving_generation_id = None;
            return Err(AppError::conflict(
                "KF18 lease renewal completed after its conservative local deadline",
            ));
        }
        self.serving.set_admission_lease_deadline(deadline.clone());
        self.local_lease_deadline = Some(deadline);
        self.serving.set_admission_blocked(false);
        Ok(())
    }

    /// Stop new requests before releasing the database lease. Releasing is
    /// best-effort safe: lease expiry remains the crash/recovery boundary.
    ///
    /// Ingress is closed first, then the database lease is released, and only
    /// then are the fleet transitions attempted. Order matters twice: the
    /// adapter refuses `Drained` while an admission lease is live, and a fleet
    /// read can fail with `?` — if the release came after those reads, that
    /// early return would orphan a live lease until TTL and block the next KF17
    /// commit. Releasing first makes every later error path harmless.
    ///
    /// On a release error the local lease is kept so the caller can retry; it
    /// is cleared only once the store confirms the lease is gone.
    pub async fn drain(&mut self) -> Result<(), AppError> {
        self.serving.set_admission_blocked(true);
        self.local_lease_deadline = None;
        self.local_serving_generation_id = None;
        if let Some(lease) = self.local_lease.take() {
            let released = match self
                .admission
                .release(
                    &lease.identity.authority_key,
                    &lease.identity.node_id,
                    lease.identity.node_incarnation_id,
                    lease.lease_id,
                )
                .await
            {
                Ok(released) => released,
                Err(error) => {
                    // Keep the handle: the lease is still ours to release.
                    self.local_lease = Some(lease);
                    return Err(error);
                }
            };
            if !released {
                return Err(AppError::conflict(
                    "serving admission lease was already replaced or absent",
                ));
            }
        }
        let member = self
            .fleet
            .read_member(&self.authority_key, &self.node_id)
            .await?;
        let mut draining = if let Some(member) = member {
            if member.node_incarnation_id != Some(self.node_incarnation_id) {
                return Err(AppError::conflict("KF19 drain refused because fleet member belongs to another process incarnation"));
            }
            match member.status {
                RuntimeFleetMemberStatus::Serving | RuntimeFleetMemberStatus::Enrolled => Some(
                    self.transition_fleet(&member, RuntimeFleetMemberStatus::Draining)
                        .await?,
                ),
                RuntimeFleetMemberStatus::Draining => Some(member),
                RuntimeFleetMemberStatus::Drained | RuntimeFleetMemberStatus::Retired => None,
                _ => {
                    return Err(AppError::conflict(
                        "KF19 member cannot enter drain from its current state",
                    ))
                }
            }
        } else {
            None
        };
        if let Some(member) = draining.take() {
            self.transition_fleet(&member, RuntimeFleetMemberStatus::Drained)
                .await?;
        }
        Ok(())
    }

    pub fn is_locally_leased(&self) -> bool {
        self.local_lease.is_some()
            && self
                .local_lease_deadline
                .as_ref()
                .is_some_and(|deadline| !deadline.is_expired())
    }
}

fn admission_lease_id(identity: &RuntimeServingNodeIdentity) -> Uuid {
    let mut name = Vec::with_capacity(256);
    name.extend_from_slice(b"kelson-serving-admission-lease/v1\0");
    for value in [&identity.authority_key, &identity.node_id] {
        name.extend_from_slice(&(value.len() as u64).to_be_bytes());
        name.extend_from_slice(value.as_bytes());
    }
    name.extend_from_slice(identity.node_incarnation_id.as_bytes());
    name.extend_from_slice(identity.activation_id.as_bytes());
    name.extend_from_slice(&identity.authority_event_sequence.to_be_bytes());
    name.extend_from_slice(&identity.fencing_epoch.to_be_bytes());
    name.extend_from_slice(&identity.generation.generation.to_be_bytes());
    name.extend_from_slice(identity.generation.sha256.as_bytes());
    Uuid::new_v5(&Uuid::NAMESPACE_OID, &name)
}

/// RF12: the exact preimage a serving generation ID is derived from.
///
/// The manifest digest is optional only so the pre-RF12 activation records remain
/// reproducible; when a signed manifest was verified it **must** be here, or the
/// generation would be identical for different signed code. A test pins both
/// forms and that the digest actually changes the result.
fn materialization_binding(
    generation_sha256: &str,
    runtime_snapshot_sha256: &str,
    executable_bundle_sha256: &str,
    manifest_digest: Option<&str>,
) -> String {
    match manifest_digest {
        Some(digest) => format!(
            "kelson-serving-materialization/v1\0{generation_sha256}\0{runtime_snapshot_sha256}\0{executable_bundle_sha256}\0{digest}"
        ),
        None => format!(
            "kelson-serving-materialization/v1\0{generation_sha256}\0{runtime_snapshot_sha256}\0{executable_bundle_sha256}"
        ),
    }
}

fn validate_sha256(name: &str, value: &str) -> Result<(), AppError> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(AppError::validation(format!(
            "{name} must be 64 lowercase hexadecimal characters"
        )));
    }
    Ok(())
}

/// Reference (non-production) artifact port: holds one already-verified
/// artifact and one materialization, and answers only for that exact target.
///
/// This is NOT the KF18 §13.6 production verifier. It performs no fetch, no
/// signature check and no byte hashing; it exists so the reconciler's state
/// machine can be exercised without a real artifact pipeline. A production
/// host must supply a port that actually verifies.
pub struct SingleArtifactPort {
    verified: VerifiedRuntimeArtifact,
    materialize: Box<
        dyn Fn(VerifiedRuntimeArtifact) -> Result<MaterializedRuntimeGeneration, AppError>
            + Send
            + Sync,
    >,
}

impl SingleArtifactPort {
    pub fn new(
        verified: VerifiedRuntimeArtifact,
        materialize: impl Fn(VerifiedRuntimeArtifact) -> Result<MaterializedRuntimeGeneration, AppError>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        Self {
            verified,
            materialize: Box::new(materialize),
        }
    }

    /// Synchronous core, so tests can assert without an executor.
    pub fn fetch_and_verify_sync(
        &self,
        target: &RuntimeGenerationRef,
    ) -> Result<&VerifiedRuntimeArtifact, AppError> {
        if &self.verified.target != target {
            return Err(AppError::conflict(
                "single artifact port holds a different generation than the requested target",
            ));
        }
        Ok(&self.verified)
    }
}

impl RuntimeGenerationArtifactPort for SingleArtifactPort {
    fn fetch_and_verify<'a>(
        &'a self,
        target: &'a RuntimeGenerationRef,
    ) -> BoxFuture<'a, Result<VerifiedRuntimeArtifact, AppError>> {
        let result = self.fetch_and_verify_sync(target).map(Clone::clone);
        Box::pin(async move { result })
    }

    fn materialize<'a>(
        &'a self,
        artifact: VerifiedRuntimeArtifact,
    ) -> BoxFuture<'a, Result<MaterializedRuntimeGeneration, AppError>> {
        let result = (self.materialize)(artifact);
        Box::pin(async move { result })
    }
}

/// Reference readiness probe: returns a report bound to the exact generation
/// it is asked about. Production must actually probe the serving plane; this
/// only proves the binding path.
pub struct StaticReadinessProbe {
    canonical_report: Vec<u8>,
}

impl StaticReadinessProbe {
    pub fn new(canonical_report: impl Into<Vec<u8>>) -> Self {
        Self {
            canonical_report: canonical_report.into(),
        }
    }
}

impl RuntimeServingReadinessProbe for StaticReadinessProbe {
    fn probe<'a>(
        &'a self,
        target: &'a RuntimeGenerationRef,
        activation_id: Uuid,
        serving_generation_id: kernel::identity::GenerationId,
    ) -> BoxFuture<'a, Result<RuntimeServingReadinessReport, AppError>> {
        let report = RuntimeServingReadinessReport {
            target: target.clone(),
            activation_id,
            serving_generation_id,
            canonical_report: self.canonical_report.clone(),
        };
        Box::pin(async move { Ok(report) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_rejects_lease_that_cannot_cover_one_request_and_rpc() {
        let invalid = DistributedServingConfig {
            admission_lease_ttl: Duration::from_secs(30),
            admission_rpc_budget: Duration::from_secs(2),
            request_timeout: Duration::from_secs(30),
            admission_safety_margin: Duration::from_secs(1),
            max_clock_skew: Duration::from_millis(250),
        };
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn admission_lease_id_is_stable_for_exact_identity_and_separated_by_incarnation() {
        let identity = RuntimeServingNodeIdentity {
            authority_key: "prod".into(),
            node_id: "node-1".into(),
            node_incarnation_id: Uuid::from_u128(1),
            activation_id: Uuid::from_u128(2),
            authority_event_sequence: 9,
            fencing_epoch: 4,
            generation: RuntimeGenerationRef {
                generation: 8,
                sha256: "a".repeat(64),
            },
        };
        assert_eq!(admission_lease_id(&identity), admission_lease_id(&identity));
        let mut restarted = identity.clone();
        restarted.node_incarnation_id = Uuid::from_u128(3);
        assert_ne!(
            admission_lease_id(&identity),
            admission_lease_id(&restarted)
        );
        let mut next_activation = identity.clone();
        next_activation.activation_id = Uuid::from_u128(4);
        assert_ne!(
            admission_lease_id(&identity),
            admission_lease_id(&next_activation)
        );
    }

    #[test]
    fn verified_artifact_is_bound_to_exact_authority_generation() {
        let expected = RuntimeGenerationRef {
            generation: 8,
            sha256: "a".repeat(64),
        };
        let exact = VerifiedRuntimeArtifact {
            target: expected.clone(),
            executable_bundle_sha256: "b".repeat(64),
            canonical_verification_report: b"signature_valid=true; signer=release-root-1".to_vec(),
            artifact_handle: "stage-1".into(),
            #[cfg(feature = "fleet-trust-enforcement")]
            verified_manifest: None,
        };
        let report_digest = exact
            .validate_for(&expected)
            .expect("verification report must be hashed");
        assert_eq!(report_digest.len(), 64);
        let wrong = RuntimeGenerationRef {
            generation: 8,
            sha256: "d".repeat(64),
        };
        assert!(exact.validate_for(&wrong).is_err());
        let mut oversized = exact.clone();
        oversized.canonical_verification_report =
            vec![b'x'; VerifiedRuntimeArtifact::MAX_REPORT_BYTES + 1];
        assert!(oversized.validate_for(&expected).is_err());
    }

    #[test]
    fn the_signed_manifest_digest_changes_the_generation_binding() {
        let generation = "a".repeat(64);
        let snapshot = "b".repeat(64);
        let bundle = "c".repeat(64);
        let manifest = "d".repeat(64);

        let without = materialization_binding(&generation, &snapshot, &bundle, None);
        // Byte-identical to the pre-RF12 preimage: old activation records replay.
        assert_eq!(
            without,
            format!("kelson-serving-materialization/v1\0{generation}\0{snapshot}\0{bundle}")
        );

        let with = materialization_binding(&generation, &snapshot, &bundle, Some(&manifest));
        // Two different signed manifests over the same bytes must not share a
        // generation identity.
        let other = materialization_binding(&generation, &snapshot, &bundle, Some(&"e".repeat(64)));
        assert_ne!(with, other);
        assert_ne!(with, without);
        assert!(with.ends_with(&manifest));
    }

    #[test]
    fn single_artifact_port_refuses_a_target_it_was_not_built_for() {
        let target = RuntimeGenerationRef {
            generation: 7,
            sha256: "a".repeat(64),
        };
        let other = RuntimeGenerationRef {
            generation: 8,
            sha256: "b".repeat(64),
        };
        let port = SingleArtifactPort::new(
            VerifiedRuntimeArtifact {
                target: target.clone(),
                executable_bundle_sha256: "c".repeat(64),
                canonical_verification_report: b"ok".to_vec(),
                artifact_handle: "stage".into(),
                #[cfg(feature = "fleet-trust-enforcement")]
                verified_manifest: None,
            },
            |_| Err(AppError::validation("not used in this test")),
        );
        assert!(port.fetch_and_verify_sync(&target).is_ok());
        assert!(port.fetch_and_verify_sync(&other).is_err());
    }

    // --- KF18 durable-port doubles ---------------------------------------
    //
    // These are test-only in-memory stand-ins for the durable stores. Their
    // `transition` methods call the real `keel_contracts` validators before
    // storing, so the end-to-end test exercises the actual state machines
    // rather than a permissive stub.

    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use keel_foundation::{AuthorizationRevision, FeatureRevision};
    use keel_runtime_data_plane::{
        ConfigRevision, Generation as SnapshotGeneration, ModulePins, RouteRevision,
        RuntimeSnapshot as DataPlaneSnapshot,
    };
    use runtime::serving::{ServingPlane, ServingRequest};

    struct MemoryAuthority {
        state: Mutex<Option<keel_contracts::RuntimeActivationState>>,
    }

    impl MemoryAuthority {
        fn new(state: keel_contracts::RuntimeActivationState) -> Self {
            Self {
                state: Mutex::new(Some(state)),
            }
        }
    }

    impl RuntimeActivationAuthority for MemoryAuthority {
        fn read<'a>(
            &'a self,
            _authority_key: &'a str,
        ) -> BoxFuture<'a, Result<Option<keel_contracts::RuntimeActivationState>, AppError>>
        {
            Box::pin(async move { Ok(self.state.lock().unwrap().clone()) })
        }

        fn prepare<'a>(
            &'a self,
            _intent: keel_contracts::RuntimeActivationIntent,
        ) -> BoxFuture<'a, Result<keel_contracts::RuntimeActivationState, AppError>> {
            Box::pin(async move { Err(AppError::internal("MemoryAuthority::prepare is not used")) })
        }

        fn commit<'a>(
            &'a self,
            _authority_key: &'a str,
            _activation_id: Uuid,
            _fencing_epoch: u64,
        ) -> BoxFuture<'a, Result<keel_contracts::RuntimeActivationState, AppError>> {
            Box::pin(async move { Err(AppError::internal("MemoryAuthority::commit is not used")) })
        }

        fn reject<'a>(
            &'a self,
            _authority_key: &'a str,
            _activation_id: Uuid,
            _fencing_epoch: u64,
            _reason_code: &'a str,
        ) -> BoxFuture<'a, Result<keel_contracts::RuntimeActivationState, AppError>> {
            Box::pin(async move { Err(AppError::internal("MemoryAuthority::reject is not used")) })
        }

        fn abandon_stale<'a>(
            &'a self,
            _authority_key: &'a str,
            _activation_id: Uuid,
            _fencing_epoch: u64,
        ) -> BoxFuture<'a, Result<keel_contracts::RuntimeActivationState, AppError>> {
            Box::pin(async move {
                Err(AppError::internal(
                    "MemoryAuthority::abandon_stale is not used",
                ))
            })
        }
    }

    struct MemoryNodes {
        record: Mutex<Option<RuntimeServingNodeRecord>>,
    }

    impl MemoryNodes {
        fn new() -> Self {
            Self {
                record: Mutex::new(None),
            }
        }
    }

    impl RuntimeServingNodeLedger for MemoryNodes {
        fn read<'a>(
            &'a self,
            _authority_key: &'a str,
            _node_id: &'a str,
        ) -> BoxFuture<'a, Result<Option<RuntimeServingNodeRecord>, AppError>> {
            Box::pin(async move { Ok(self.record.lock().unwrap().clone()) })
        }

        fn transition<'a>(
            &'a self,
            transition: RuntimeServingNodeTransition,
        ) -> BoxFuture<'a, Result<RuntimeServingNodeRecord, AppError>> {
            Box::pin(async move {
                let mut slot = self.record.lock().unwrap();
                // Real state-machine validation, exactly as the DB adapters do.
                keel_contracts::validate_node_transition(slot.as_ref(), &transition)?;
                let state_sequence = slot
                    .as_ref()
                    .map_or(1, |current| current.state_sequence + 1);
                let record = RuntimeServingNodeRecord {
                    identity: transition.identity,
                    status: transition.next_status,
                    state_sequence,
                    runtime_snapshot_sha256: transition.runtime_snapshot_sha256,
                    executable_bundle_sha256: transition.executable_bundle_sha256,
                    verification_report_sha256: transition.verification_report_sha256,
                    readiness_report_sha256: transition.readiness_report_sha256,
                    failure_code: transition.failure_code,
                };
                *slot = Some(record.clone());
                Ok(record)
            })
        }
    }

    struct MemoryAdmission {
        live: Mutex<Option<RuntimeServingAdmissionLease>>,
    }

    impl MemoryAdmission {
        fn new() -> Self {
            Self {
                live: Mutex::new(None),
            }
        }
    }

    impl RuntimeServingAdmissionAuthority for MemoryAdmission {
        fn acquire<'a>(
            &'a self,
            lease: RuntimeServingAdmissionLease,
        ) -> BoxFuture<'a, Result<(), AppError>> {
            Box::pin(async move {
                lease.validate()?;
                let mut live = self.live.lock().unwrap();
                if let Some(existing) = live.as_ref() {
                    if existing.lease_id != lease.lease_id {
                        return Err(AppError::conflict(
                            "another admission lease is already live for a different identity",
                        ));
                    }
                }
                *live = Some(lease);
                Ok(())
            })
        }

        fn renew<'a>(
            &'a self,
            lease: RuntimeServingAdmissionLease,
        ) -> BoxFuture<'a, Result<(), AppError>> {
            Box::pin(async move {
                lease.validate()?;
                let mut live = self.live.lock().unwrap();
                match live.as_ref() {
                    Some(existing) if existing.lease_id == lease.lease_id => {
                        *live = Some(lease);
                        Ok(())
                    }
                    _ => Err(AppError::conflict(
                        "no matching live admission lease to renew",
                    )),
                }
            })
        }

        fn release<'a>(
            &'a self,
            authority_key: &'a str,
            node_id: &'a str,
            node_incarnation_id: Uuid,
            lease_id: Uuid,
        ) -> BoxFuture<'a, Result<bool, AppError>> {
            Box::pin(async move {
                let mut live = self.live.lock().unwrap();
                let matched = live.as_ref().is_some_and(|lease| {
                    lease.lease_id == lease_id
                        && lease.identity.node_incarnation_id == node_incarnation_id
                        && lease.identity.authority_key == authority_key
                        && lease.identity.node_id == node_id
                });
                if matched {
                    *live = None;
                }
                Ok(matched)
            })
        }
    }

    struct MemoryFleet {
        records: Mutex<BTreeMap<String, RuntimeFleetMemberRecord>>,
    }

    impl MemoryFleet {
        fn new() -> Self {
            Self {
                records: Mutex::new(BTreeMap::new()),
            }
        }
    }

    impl RuntimeServingFleetAuthority for MemoryFleet {
        fn read_member<'a>(
            &'a self,
            _authority_key: &'a str,
            node_id: &'a str,
        ) -> BoxFuture<'a, Result<Option<RuntimeFleetMemberRecord>, AppError>> {
            Box::pin(async move { Ok(self.records.lock().unwrap().get(node_id).cloned()) })
        }

        fn transition<'a>(
            &'a self,
            transition: RuntimeFleetMembershipTransition,
        ) -> BoxFuture<'a, Result<RuntimeFleetMemberRecord, AppError>> {
            Box::pin(async move {
                let mut records = self.records.lock().unwrap();
                let current = records.get(&transition.node_id).cloned();
                // Real state-machine validation, exactly as the DB adapters do.
                keel_contracts::validate_fleet_transition(current.as_ref(), &transition)?;
                let membership_epoch = current
                    .as_ref()
                    .map_or(1, |record| record.membership_epoch + 1);
                let record = RuntimeFleetMemberRecord {
                    authority_key: transition.authority_key,
                    node_id: transition.node_id,
                    status: transition.next_status,
                    membership_epoch,
                    node_incarnation_id: transition.node_incarnation_id,
                    protocol_version: transition.protocol_version,
                    capabilities_sha256: transition.capabilities_sha256,
                    failure_code: transition.failure_code,
                };
                records.insert(record.node_id.clone(), record.clone());
                Ok(record)
            })
        }

        fn read_status<'a>(
            &'a self,
            _authority_key: &'a str,
        ) -> BoxFuture<'a, Result<Option<keel_contracts::RuntimeServingFleetStatus>, AppError>>
        {
            Box::pin(async move { Ok(None) })
        }

        fn seal_legacy_bridge<'a>(
            &'a self,
            _authority_key: &'a str,
            _expected_membership_epoch: u64,
            _expected_inventory_sha256: &'a str,
        ) -> BoxFuture<'a, Result<keel_contracts::RuntimeServingFleetStatus, AppError>> {
            Box::pin(async move {
                Err(AppError::internal(
                    "MemoryFleet::seal_legacy_bridge is not used",
                ))
            })
        }

        fn assert_node_eligible<'a>(
            &'a self,
            _authority_key: &'a str,
            node_id: &'a str,
            incarnation: Uuid,
        ) -> BoxFuture<'a, Result<(), AppError>> {
            Box::pin(async move {
                let records = self.records.lock().unwrap();
                let member = records.get(node_id).ok_or_else(|| {
                    AppError::denied("serving node is absent from the fleet inventory")
                })?;
                if member.node_incarnation_id != Some(incarnation)
                    || member.protocol_version < KF19_SERVING_PROTOCOL_VERSION
                    || member.capabilities_sha256.is_none()
                    || !matches!(
                        member.status,
                        RuntimeFleetMemberStatus::Enrolled | RuntimeFleetMemberStatus::Serving
                    )
                {
                    return Err(AppError::denied(
                        "serving node is not enrolled for this process incarnation and KF19 protocol",
                    ));
                }
                Ok(())
            })
        }
    }

    const AUTHORITY_KEY: &str = "kf18-test";
    const NODE_ID: &str = "node-1";

    fn active_state(
        generation: u64,
        activation_id: Uuid,
    ) -> keel_contracts::RuntimeActivationState {
        keel_contracts::RuntimeActivationState {
            authority_key: AUTHORITY_KEY.into(),
            event_sequence: 1,
            highest_generation: generation,
            fencing_epoch: 1,
            active: Some(RuntimeGenerationRef {
                generation,
                sha256: "a".repeat(64),
            }),
            active_activation_id: Some(activation_id),
            pending: None,
            status: RuntimeActivationStatus::Active,
        }
    }

    /// Seed the fleet through its real state machine: a first `Expected` event
    /// (no epoch, no incarnation) then `Enrolled` (protocol 19, capabilities
    /// digest, exact incarnation). `validate_fleet_transition` rejects any other
    /// first event, so the fixture cannot shortcut this.
    async fn seed_fleet_enrolled(fleet: &MemoryFleet, incarnation: Uuid) {
        fleet
            .transition(RuntimeFleetMembershipTransition {
                authority_key: AUTHORITY_KEY.into(),
                node_id: NODE_ID.into(),
                operation_id: Uuid::new_v4(),
                expected_membership_epoch: None,
                next_status: RuntimeFleetMemberStatus::Expected,
                node_incarnation_id: None,
                protocol_version: 0,
                capabilities_sha256: None,
                failure_code: None,
            })
            .await
            .expect("declare expected fleet member");
        fleet
            .transition(RuntimeFleetMembershipTransition {
                authority_key: AUTHORITY_KEY.into(),
                node_id: NODE_ID.into(),
                operation_id: Uuid::new_v4(),
                expected_membership_epoch: Some(1),
                next_status: RuntimeFleetMemberStatus::Enrolled,
                node_incarnation_id: Some(incarnation),
                protocol_version: KF19_SERVING_PROTOCOL_VERSION,
                capabilities_sha256: Some("c".repeat(64)),
                failure_code: None,
            })
            .await
            .expect("enroll exact process incarnation");
    }

    fn artifact_for(target: &RuntimeGenerationRef) -> VerifiedRuntimeArtifact {
        VerifiedRuntimeArtifact {
            target: target.clone(),
            executable_bundle_sha256: "b".repeat(64),
            canonical_verification_report: b"signature_valid=true".to_vec(),
            artifact_handle: "stage-1".into(),
            #[cfg(feature = "fleet-trust-enforcement")]
            verified_manifest: None,
        }
    }

    fn materialized_for(generation: u64) -> MaterializedRuntimeGeneration {
        let snapshot = DataPlaneSnapshot::new(
            SnapshotGeneration::new(generation),
            RouteRevision {
                manifests_hash: "d".repeat(64),
                artifact_digest: "e".repeat(64),
            },
            ConfigRevision {
                version: 1,
                hash: "f".repeat(64),
            },
            FeatureRevision(1),
            AuthorizationRevision(1),
            ModulePins::default(),
        );
        MaterializedRuntimeGeneration {
            snapshot,
            behaviour: ResolvedBehaviour::default(),
            handlers: HashMap::new(),
            #[cfg(feature = "fleet-trust-enforcement")]
            handler_digests: HashMap::new(),
        }
    }

    /// No public accessor exposes the plane's admission gate, so observe it
    /// through the same request path a request would take: an unblocked plane
    /// falls through to routing (not-found here) while a blocked one fails with
    /// the `ADMISSION_BLOCKED` conflict.
    async fn admission_is_blocked(plane: &Arc<ServingPlane>) -> bool {
        let request = ServingRequest {
            method: "GET".into(),
            path: "/probe".into(),
            params: BTreeMap::new(),
            query: BTreeMap::new(),
            body: serde_json::Value::Null,
            principal: None,
            accepts_html: false,
        };
        match plane.handle(request).await {
            Ok(_) => false,
            Err(error) => error.message.contains("ADMISSION_BLOCKED"),
        }
    }

    /// Regression: a failed drain must not strand the database admission lease.
    ///
    /// `drain` clears the local deadline but a fleet check can still fail with
    /// `?` before the release. If the local lease were only taken at the
    /// release site, that early return would orphan a live DB lease until TTL,
    /// which blocks a KF17 commit. Taking it up front means the lease is
    /// released even on the error path.
    #[tokio::test]
    async fn a_failed_drain_still_releases_the_admission_lease() {
        let plane = Arc::new(ServingPlane::new(Generation::new(0, "cold-boot")));
        let activation = plane
            .claim_activation_authority()
            .expect("claiming the activation authority");
        let request_timeout = activation.request_timeout();

        let incarnation = Uuid::new_v4();
        let activation_id = Uuid::new_v4();
        let target = RuntimeGenerationRef {
            generation: 1,
            sha256: "a".repeat(64),
        };

        let fleet = Arc::new(MemoryFleet::new());
        seed_fleet_enrolled(&fleet, incarnation).await;
        let authority = Arc::new(MemoryAuthority::new(active_state(1, activation_id)));
        let nodes = Arc::new(MemoryNodes::new());
        let admission = Arc::new(MemoryAdmission::new());

        let artifacts = Arc::new(SingleArtifactPort::new(
            artifact_for(&target),
            move |_artifact| Ok(materialized_for(1)),
        ));
        let readiness = Arc::new(StaticReadinessProbe::new(b"ready".to_vec()));

        let mut reconciler = DistributedServingReconciler::new(
            AUTHORITY_KEY.into(),
            NODE_ID.into(),
            incarnation,
            authority,
            nodes,
            admission.clone(),
            fleet.clone(),
            artifacts,
            readiness,
            activation,
            DistributedServingConfig {
                admission_lease_ttl: Duration::from_secs(45),
                admission_rpc_budget: Duration::from_secs(2),
                request_timeout,
                admission_safety_margin: Duration::from_secs(1),
                max_clock_skew: Duration::from_millis(250),
            },
        )
        .expect("reconciler config is valid");

        reconciler
            .reconcile()
            .await
            .expect("reconcile reaches serving and takes a lease");
        assert!(reconciler.is_locally_leased(), "a live lease is held");

        // Make the fleet look like another process incarnation so `drain`'s
        // first fallible step fails, exercising the early-return path.
        let mut member = fleet
            .read_member(AUTHORITY_KEY, NODE_ID)
            .await
            .unwrap()
            .expect("member exists");
        member.node_incarnation_id = Some(Uuid::new_v4());
        fleet
            .records
            .lock()
            .unwrap()
            .insert(NODE_ID.to_string(), member);

        let outcome = reconciler.drain().await;
        assert!(
            outcome.is_err(),
            "drain refuses when the fleet member belongs to another incarnation"
        );
        assert!(
            admission.live.lock().unwrap().is_none(),
            "the database admission lease must be released even though drain failed"
        );
    }

    /// Regression: every failed renewal must close ingress, including the
    /// fleet-read failures that previously returned through `?` before the
    /// fail-closed block. A renewal that did not happen must not leave ingress
    /// open on a local deadline the store no longer backs.
    #[tokio::test]
    async fn a_fleet_read_failure_during_renewal_closes_ingress() {
        let plane = Arc::new(ServingPlane::new(Generation::new(0, "cold-boot")));
        let activation = plane
            .claim_activation_authority()
            .expect("claiming the activation authority");
        let request_timeout = activation.request_timeout();

        let incarnation = Uuid::new_v4();
        let activation_id = Uuid::new_v4();
        let target = RuntimeGenerationRef {
            generation: 1,
            sha256: "a".repeat(64),
        };

        let fleet = Arc::new(MemoryFleet::new());
        seed_fleet_enrolled(&fleet, incarnation).await;
        let authority = Arc::new(MemoryAuthority::new(active_state(1, activation_id)));
        let nodes = Arc::new(MemoryNodes::new());
        let admission = Arc::new(MemoryAdmission::new());

        let artifacts = Arc::new(SingleArtifactPort::new(
            artifact_for(&target),
            move |_artifact| Ok(materialized_for(1)),
        ));
        let readiness = Arc::new(StaticReadinessProbe::new(b"ready".to_vec()));

        let mut reconciler = DistributedServingReconciler::new(
            AUTHORITY_KEY.into(),
            NODE_ID.into(),
            incarnation,
            authority,
            nodes,
            admission,
            fleet.clone(),
            artifacts,
            readiness,
            activation,
            DistributedServingConfig {
                admission_lease_ttl: Duration::from_secs(45),
                admission_rpc_budget: Duration::from_secs(2),
                request_timeout,
                admission_safety_margin: Duration::from_secs(1),
                max_clock_skew: Duration::from_millis(250),
            },
        )
        .expect("reconciler config is valid");

        reconciler
            .reconcile()
            .await
            .expect("reconcile reaches serving");
        assert!(
            !admission_is_blocked(&plane).await,
            "ingress is open after a successful reconcile"
        );

        // The member disappears: the renewal's fleet read yields Ok(None).
        fleet.records.lock().unwrap().remove(NODE_ID);

        let outcome = reconciler.renew_admission_lease().await;
        assert!(outcome.is_err(), "renewal fails when the member is gone");
        assert!(
            admission_is_blocked(&plane).await,
            "a failed renewal must close ingress"
        );
        assert!(
            !reconciler.is_locally_leased(),
            "the stale local lease is dropped"
        );
    }

    #[tokio::test]
    async fn reconcile_reaches_serving_against_a_real_plane() {
        let plane = Arc::new(ServingPlane::new(Generation::new(0, "cold-boot")));
        let activation = plane
            .claim_activation_authority()
            .expect("claiming the activation authority");
        let request_timeout = activation.request_timeout();

        let incarnation = Uuid::new_v4();
        let activation_id = Uuid::new_v4();
        let target = RuntimeGenerationRef {
            generation: 1,
            sha256: "a".repeat(64),
        };

        let fleet = Arc::new(MemoryFleet::new());
        seed_fleet_enrolled(&fleet, incarnation).await;

        let authority = Arc::new(MemoryAuthority::new(active_state(1, activation_id)));
        let nodes = Arc::new(MemoryNodes::new());
        let admission = Arc::new(MemoryAdmission::new());

        let artifacts = Arc::new(SingleArtifactPort::new(
            artifact_for(&target),
            move |_artifact| Ok(materialized_for(1)),
        ));
        let readiness = Arc::new(StaticReadinessProbe::new(b"ready".to_vec()));

        let mut reconciler = DistributedServingReconciler::new(
            AUTHORITY_KEY.into(),
            NODE_ID.into(),
            incarnation,
            authority.clone(),
            nodes.clone(),
            admission.clone(),
            fleet.clone(),
            artifacts,
            readiness,
            activation,
            DistributedServingConfig {
                admission_lease_ttl: Duration::from_secs(45),
                admission_rpc_budget: Duration::from_secs(2),
                request_timeout,
                admission_safety_margin: Duration::from_secs(1),
                max_clock_skew: Duration::from_millis(250),
            },
        )
        .expect("reconciler config is valid");

        let reached = reconciler
            .reconcile()
            .await
            .expect("reconcile drives the state machine to serving");
        assert_eq!(reached, 1);

        let record = nodes
            .read(AUTHORITY_KEY, NODE_ID)
            .await
            .unwrap()
            .expect("node record exists");
        assert_eq!(record.status, RuntimeServingNodeStatus::Serving);
        assert_eq!(record.identity.activation_id, activation_id);

        let member = fleet
            .read_member(AUTHORITY_KEY, NODE_ID)
            .await
            .unwrap()
            .expect("fleet member exists");
        assert_eq!(member.status, RuntimeFleetMemberStatus::Serving);

        assert!(reconciler.is_locally_leased());
        assert!(
            !admission_is_blocked(&plane).await,
            "admission must be open after a successful reconcile"
        );
    }

    #[tokio::test]
    async fn stale_authority_head_is_rejected_and_keeps_admission_blocked() {
        let plane = Arc::new(ServingPlane::new(Generation::new(0, "cold-boot")));
        let activation = plane
            .claim_activation_authority()
            .expect("claiming the activation authority");
        let request_timeout = activation.request_timeout();

        let incarnation = Uuid::new_v4();
        let activation_id = Uuid::new_v4();

        let fleet = Arc::new(MemoryFleet::new());
        seed_fleet_enrolled(&fleet, incarnation).await;

        // Authority head says generation 7; the artifact port only holds 8.
        let authority = Arc::new(MemoryAuthority::new(active_state(7, activation_id)));
        let nodes = Arc::new(MemoryNodes::new());
        let admission = Arc::new(MemoryAdmission::new());

        let held = RuntimeGenerationRef {
            generation: 8,
            sha256: "b".repeat(64),
        };
        let artifacts = Arc::new(SingleArtifactPort::new(artifact_for(&held), |_| {
            Err(AppError::internal(
                "materialize must not be called for a stale head",
            ))
        }));
        let readiness = Arc::new(StaticReadinessProbe::new(b"ready".to_vec()));

        let mut reconciler = DistributedServingReconciler::new(
            AUTHORITY_KEY.into(),
            NODE_ID.into(),
            incarnation,
            authority.clone(),
            nodes.clone(),
            admission.clone(),
            fleet.clone(),
            artifacts,
            readiness,
            activation,
            DistributedServingConfig {
                admission_lease_ttl: Duration::from_secs(45),
                admission_rpc_budget: Duration::from_secs(2),
                request_timeout,
                admission_safety_margin: Duration::from_secs(1),
                max_clock_skew: Duration::from_millis(250),
            },
        )
        .expect("reconciler config is valid");

        let result = reconciler.reconcile().await;
        assert!(
            result.is_err(),
            "a stale authority head must not be reconciled to serving"
        );
        assert!(
            admission_is_blocked(&plane).await,
            "admission must stay closed when the head conflicts with the artifact"
        );
    }

    /// RF12 gate, exercised inside the live reconcile loop: a verified signed
    /// manifest whose handler digests do not match what was materialized must
    /// prevent `Serving`, mark the node `Failed`, and keep admission closed.
    ///
    /// This is the half of the artifact contract that the reference ports can
    /// honestly test without a production verifier: the bytes-to-claim binding.
    /// The cryptographic half (`verify_signed`) needs a host-supplied trust root
    /// and a real artifact pipeline, and is not claimed here.
    #[cfg(feature = "fleet-trust-enforcement")]
    #[tokio::test]
    async fn a_signed_manifest_handler_mismatch_fails_the_node_and_stays_closed() {
        use crate::executable_manifest::{
            verify_signed, BuildProvenance, ExecutableArtifactManifest, ExecutableHandler,
            ExecutableManifestExpectation, ExecutableModule, EXECUTABLE_ARTIFACT_ROLE,
            EXECUTABLE_MANIFEST_SCHEMA,
        };
        use keel_integrity::signature::{sha256_hex, SigningKey, TrustRoot};

        let plane = Arc::new(ServingPlane::new(Generation::new(0, "cold-boot")));
        let activation = plane
            .claim_activation_authority()
            .expect("claiming the activation authority");
        let request_timeout = activation.request_timeout();

        let incarnation = Uuid::new_v4();
        let activation_id = Uuid::new_v4();
        let target = RuntimeGenerationRef {
            generation: 1,
            sha256: "a".repeat(64),
        };
        let bundle_sha256 = "b".repeat(64);

        // A real Ed25519 key and a trust root that authorises it for the
        // executable-artifact role.
        let signing = SigningKey::from_seed(&[3u8; 32]).expect("fixture signing key");
        let trust = TrustRoot::from_toml(&format!(
            r#"
[policy]
mode = "enforce"

[roles]
{role} = ["builder-1"]

[[key]]
id = "builder-1"
public_key = "{pubkey}"
"#,
            role = EXECUTABLE_ARTIFACT_ROLE,
            pubkey = signing.public_key_hex()
        ))
        .expect("trust root parses");

        // The manifest attests handler "svc" with bytes the materializer will
        // NOT produce — the mismatch the gate must catch.
        let manifest = ExecutableArtifactManifest {
            schema: EXECUTABLE_MANIFEST_SCHEMA.into(),
            generation: target.clone(),
            abi: "kelson.handler.v1".into(),
            module: ExecutableModule {
                name: "svc".into(),
                version: "1.0.0".into(),
                sha256: "c".repeat(64),
            },
            dependency_closure: Vec::new(),
            build_provenance: BuildProvenance {
                builder: "ci".into(),
                source_commit: "0".repeat(40),
                reproducible: true,
            },
            executable_bundle_sha256: bundle_sha256.clone(),
            handlers: vec![ExecutableHandler {
                id: "svc".into(),
                sha256: "d".repeat(64),
            }],
        };
        let statement = serde_json::to_vec(&manifest).expect("manifest serialises");
        let envelope = signing.sign("builder-1", &statement);
        let verified_manifest = verify_signed(
            &statement,
            &serde_json::to_string(&envelope).expect("envelope serialises"),
            &trust,
            &ExecutableManifestExpectation {
                generation: &target,
                abi: "kelson.handler.v1",
                executable_bundle_sha256: &bundle_sha256,
            },
        )
        .expect("signed manifest verifies");

        let fleet = Arc::new(MemoryFleet::new());
        seed_fleet_enrolled(&fleet, incarnation).await;
        let authority = Arc::new(MemoryAuthority::new(active_state(1, activation_id)));
        let nodes = Arc::new(MemoryNodes::new());
        let admission = Arc::new(MemoryAdmission::new());

        let mut artifact = artifact_for(&target);
        artifact.executable_bundle_sha256 = bundle_sha256;
        artifact.verified_manifest = Some(verified_manifest);
        let artifacts = Arc::new(SingleArtifactPort::new(artifact, move |_a| {
            let mut m = materialized_for(1);
            // What the materializer really produced differs from the signed
            // claim digest for handler "svc" ("d"*64).
            // The handler is never executed: the manifest gate refuses the
            // generation before publication, which is the behaviour under test.
            let handler: ServingHandler = Arc::new(|_, _, _| Box::pin(async { unreachable!() }));
            m.handlers.insert("svc".into(), handler);
            m.handler_digests.insert("svc".into(), sha256_hex(b"altered bytes"));
            Ok(m)
        }));
        let readiness = Arc::new(StaticReadinessProbe::new(b"ready".to_vec()));

        let mut reconciler = DistributedServingReconciler::new(
            AUTHORITY_KEY.into(),
            NODE_ID.into(),
            incarnation,
            authority,
            nodes.clone(),
            admission,
            fleet,
            artifacts,
            readiness,
            activation,
            DistributedServingConfig {
                admission_lease_ttl: Duration::from_secs(45),
                admission_rpc_budget: Duration::from_secs(2),
                request_timeout,
                admission_safety_margin: Duration::from_secs(1),
                max_clock_skew: Duration::from_millis(250),
            },
        )
        .expect("reconciler config is valid");

        let result = reconciler.reconcile().await;
        assert!(
            result.is_err(),
            "a handler that differs from the signed manifest must not reach serving"
        );
        let record = nodes
            .read(AUTHORITY_KEY, NODE_ID)
            .await
            .unwrap()
            .expect("node record exists");
        assert_eq!(
            record.status,
            RuntimeServingNodeStatus::Failed,
            "the reconciler must record the manifest mismatch as a terminal failure"
        );
        assert_eq!(
            record.failure_code.as_deref(),
            Some("executable_manifest_handler_mismatch")
        );
        assert!(
            admission_is_blocked(&plane).await,
            "admission must stay closed when handler bytes do not match the signed claim"
        );
    }
}
