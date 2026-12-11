//! Delta Transport Protocol & Distributed State Machine (KDEF Wave 1 / D0-D3).
//!
//! Provides two-phase preparation and atomic commit across control plane coordinators
//! and edge data plane nodes with quorum verification, stream resync, and crash recovery.

use eghil_integrity::signature::{SignatureEnvelope, SigningKey, TrustRoot, ENVELOPE_ALG};
use kernel::digest::ContentDigest;
use kernel::error::AppError;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Outbound delta envelope broadcast from control plane coordinator to edge nodes.
///
/// Authenticated with a real Ed25519 signature (ADR 0034 / D-99) over its canonical
/// bytes and verified against the pinned trust root. An envelope whose signer is not
/// trusted, whose signature is malformed, or whose payload was altered is refused
/// fail-closed — there is no path that accepts an unsigned or untrusted envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeltaUpdateEnvelope {
    pub change_set_id: String,
    pub base_rev: u64,
    pub target_rev: u64,
    pub sha256_digest: [u8; 32],
    /// Detached Ed25519 signature envelope (alg / key_id / sig) over `canonical_bytes`.
    pub signature: SignatureEnvelope,
    pub resources: Vec<String>,
    pub is_compacted_snapshot: bool,
}

impl DeltaUpdateEnvelope {
    /// Deterministic, length-prefixed encoding of every security-relevant field.
    /// Length prefixes remove the concatenation ambiguity of the legacy layout, and
    /// `is_compacted_snapshot` is covered so flipping it cannot escape the signature.
    fn canonical_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&(self.change_set_id.len() as u64).to_be_bytes());
        bytes.extend_from_slice(self.change_set_id.as_bytes());
        bytes.extend_from_slice(&self.base_rev.to_be_bytes());
        bytes.extend_from_slice(&self.target_rev.to_be_bytes());
        bytes.push(u8::from(self.is_compacted_snapshot));
        bytes.extend_from_slice(&(self.resources.len() as u64).to_be_bytes());
        for r in &self.resources {
            bytes.extend_from_slice(&(r.len() as u64).to_be_bytes());
            bytes.extend_from_slice(r.as_bytes());
        }
        bytes
    }

    fn build(
        change_set_id: impl Into<String>,
        base_rev: u64,
        target_rev: u64,
        resources: Vec<String>,
        is_compacted_snapshot: bool,
        signing: &SigningKey,
        key_id: &str,
    ) -> Self {
        let mut env = Self {
            change_set_id: change_set_id.into(),
            base_rev,
            target_rev,
            sha256_digest: [0u8; 32],
            signature: SignatureEnvelope {
                alg: ENVELOPE_ALG.to_string(),
                key_id: key_id.to_string(),
                sig: String::new(),
            },
            resources,
            is_compacted_snapshot,
        };
        let bytes = env.canonical_bytes();
        env.sha256_digest = *ContentDigest::of_bytes(&bytes).as_bytes();
        env.signature = signing.sign(key_id, &bytes);
        env
    }

    /// Builds and signs a delta envelope with a real Ed25519 key.
    pub fn new(
        change_set_id: impl Into<String>,
        base_rev: u64,
        target_rev: u64,
        resources: Vec<String>,
        signing: &SigningKey,
        key_id: &str,
    ) -> Self {
        Self::build(
            change_set_id,
            base_rev,
            target_rev,
            resources,
            false,
            signing,
            key_id,
        )
    }

    /// Creates and signs a full-snapshot envelope when history compaction requires full state sync.
    pub fn new_full_snapshot(
        change_set_id: impl Into<String>,
        target_rev: u64,
        resources: Vec<String>,
        signing: &SigningKey,
        key_id: &str,
    ) -> Self {
        Self::build(
            change_set_id,
            0,
            target_rev,
            resources,
            true,
            signing,
            key_id,
        )
    }

    /// Verifies payload integrity AND the Ed25519 signature against the trust root.
    ///
    /// Fail-closed: a digest mismatch, an untrusted/revoked signer, a malformed
    /// envelope, or a bad signature all refuse with `ERR_SIG_TAMPER` carrying the
    /// named `KSN_ATTESTATION_*` cause.
    pub fn verify_integrity(&self, trust: &TrustRoot) -> Result<(), AppError> {
        let bytes = self.canonical_bytes();
        let digest = ContentDigest::of_bytes(&bytes);
        if digest.as_bytes() != &self.sha256_digest {
            return Err(AppError::conflict(
                "ERR_SIG_TAMPER: DeltaUpdateEnvelope payload digest mismatch",
            ));
        }
        self.signature
            .verify(trust, &bytes)
            .map_err(|e| AppError::conflict(format!("ERR_SIG_TAMPER: {e}")))?;
        Ok(())
    }
}

/// Acknowledgment sent from edge node upon off-path preparation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodePreparedAck {
    pub node_id: String,
    pub change_set_id: String,
    pub target_rev: u64,
    pub checksum: [u8; 32],
    pub prepared: bool,
    pub error: Option<String>,
}

/// Commit order issued by coordinator upon achieving quorum.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitOrder {
    pub change_set_id: String,
    pub epoch: u64,
    pub fence_token: u64,
}

/// Node activation report delivered to coordinator following CAS atomic swap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeActivatedReport {
    pub node_id: String,
    pub epoch: u64,
    pub in_flight_draining: usize,
    pub status: String,
}

/// Coordinator state machine driving two-phase commit over edge fleet.
pub struct DeltaTransportCoordinator {
    pub current_epoch: u64,
    pub active_nodes: HashSet<String>,
    pub compaction_watermark: u64,
    trust: TrustRoot,
    applied: HashSet<String>,
    pending_proposal: Option<DeltaUpdateEnvelope>,
    prepared_nodes: HashSet<String>,
    quorum_size: usize,
}

impl DeltaTransportCoordinator {
    pub fn new(
        initial_epoch: u64,
        nodes: impl IntoIterator<Item = String>,
        trust: TrustRoot,
    ) -> Self {
        let active_nodes: HashSet<String> = nodes.into_iter().collect();
        let quorum_size = (active_nodes.len() / 2) + 1;
        Self {
            current_epoch: initial_epoch,
            active_nodes,
            compaction_watermark: 0,
            trust,
            applied: HashSet::new(),
            pending_proposal: None,
            prepared_nodes: HashSet::new(),
            quorum_size,
        }
    }

    pub fn set_compaction_watermark(&mut self, watermark: u64) {
        self.compaction_watermark = watermark;
    }

    /// Initiates a delta update broadcast proposal.
    ///
    /// Refuses a replayed change set (one already committed) and verifies the
    /// envelope's digest and Ed25519 signature against the pinned trust root before
    /// any node is asked to prepare.
    pub fn propose(&mut self, envelope: DeltaUpdateEnvelope) -> Result<(), AppError> {
        if self.applied.contains(&envelope.change_set_id) {
            return Err(AppError::conflict(format!(
                "ERR_DELTA_REPLAY: change set {:?} has already been committed",
                envelope.change_set_id
            )));
        }
        envelope.verify_integrity(&self.trust)?;
        self.prepared_nodes.clear();
        self.pending_proposal = Some(envelope);
        Ok(())
    }

    /// Records node preparation acknowledgment and checks whether quorum is achieved.
    pub fn receive_ack(&mut self, ack: NodePreparedAck) -> Result<bool, AppError> {
        let proposal = self
            .pending_proposal
            .as_ref()
            .ok_or_else(|| AppError::conflict("No pending proposal to acknowledge"))?;

        if ack.change_set_id != proposal.change_set_id {
            return Err(AppError::conflict(format!(
                "Mismatched change_set_id: expected {}, got {}",
                proposal.change_set_id, ack.change_set_id
            )));
        }

        if !ack.prepared {
            return Err(AppError::conflict(format!(
                "Node {} rejected proposal: {:?}",
                ack.node_id, ack.error
            )));
        }

        self.prepared_nodes.insert(ack.node_id);
        Ok(self.prepared_nodes.len() >= self.quorum_size)
    }

    /// Issues commit order if quorum is satisfied.
    pub fn issue_commit(&mut self, fence_token: u64) -> Result<CommitOrder, AppError> {
        let proposal = self
            .pending_proposal
            .take()
            .ok_or_else(|| AppError::conflict("No pending proposal to commit"))?;

        if self.prepared_nodes.len() < self.quorum_size {
            return Err(AppError::conflict(format!(
                "Quorum not achieved: have {} prepared nodes, need {}",
                self.prepared_nodes.len(),
                self.quorum_size
            )));
        }

        self.current_epoch = proposal.target_rev;
        self.applied.insert(proposal.change_set_id.clone());
        Ok(CommitOrder {
            change_set_id: proposal.change_set_id,
            epoch: self.current_epoch,
            fence_token,
        })
    }

    /// Handles stream resync for an edge node reconnecting after disconnection.
    /// If edge node base rev is compacted, returns error triggering full snapshot.
    pub fn handle_resync(&self, edge_base_rev: u64) -> Result<(), AppError> {
        if edge_base_rev < self.compaction_watermark {
            return Err(AppError::conflict(
                "ERR_DELTA_HISTORY_COMPACTED: base revision compacted, full snapshot required",
            ));
        }
        Ok(())
    }
}

/// Durable Intent Journal for crash recovery and power-loss simulation (KDEF-138).
#[derive(Debug, Default, Clone)]
pub struct DurableIntentJournal {
    pub committed_epoch: u64,
    pub uncommitted_intent: Option<(String, u64, [u8; 32])>,
}

impl DurableIntentJournal {
    pub fn new(initial_epoch: u64) -> Self {
        Self {
            committed_epoch: initial_epoch,
            uncommitted_intent: None,
        }
    }

    pub fn record_intent(
        &mut self,
        change_set_id: &str,
        target_epoch: u64,
        digest: [u8; 32],
    ) -> Result<(), AppError> {
        self.uncommitted_intent = Some((change_set_id.to_string(), target_epoch, digest));
        Ok(())
    }

    pub fn mark_committed(&mut self, change_set_id: &str) -> Result<(), AppError> {
        if let Some((id, epoch, _)) = &self.uncommitted_intent {
            if id == change_set_id {
                self.committed_epoch = *epoch;
                self.uncommitted_intent = None;
                return Ok(());
            }
        }
        Err(AppError::conflict("Intent not found for commit"))
    }

    /// Recovers state after a crash/restart.
    /// Safely discards uncommitted candidate and preserves last known clean baseline epoch.
    pub fn recover_boot_state(&mut self) -> u64 {
        if self.uncommitted_intent.is_some() {
            // Discard uncommitted candidate
            self.uncommitted_intent = None;
        }
        self.committed_epoch
    }
}
