//! Durable Checkpointing, State Digesting, and Split-Brain Fencing (P13.3).

use super::execution::{AgentExecution, AgentExecutionState};
use kernel::digest::ContentDigest;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq, Clone)]
pub enum CheckpointError {
    #[error("CHECKPOINT_STALE_FENCE: Stale fencing token {attempted}: active fence is {current}")]
    StaleFencingToken { current: u64, attempted: u64 },

    #[error("CHECKPOINT_DIGEST_CORRUPTED: Digest mismatch: expected {expected}, actual {actual}")]
    CorruptedDigest { expected: String, actual: String },
}

/// An immutable checkpoint of an agent's execution state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCheckpoint {
    pub checkpoint_id: String,
    pub execution_id: String,
    pub step_number: u32,
    pub fencing_token: u64,
    pub state: AgentExecutionState,
    pub state_digest: String,
}

impl AgentCheckpoint {
    /// Captures a new checkpoint with monotonic fencing token validation.
    pub fn capture(
        execution: &AgentExecution,
        fencing_token: u64,
        last_fencing_token: u64,
    ) -> Result<Self, CheckpointError> {
        // Enforce monotonic fencing token to prevent split-brain worker overwrites
        if fencing_token <= last_fencing_token {
            return Err(CheckpointError::StaleFencingToken {
                current: last_fencing_token,
                attempted: fencing_token,
            });
        }

        let state_repr = format!("{:?}", execution.state);
        let preimage = format!(
            "{}:{}:{}:{}",
            execution.execution_id, execution.current_step, fencing_token, state_repr
        );
        let digest = ContentDigest::of_bytes(preimage.as_bytes()).to_hex();

        Ok(Self {
            checkpoint_id: format!("{}-chk-{}", execution.execution_id, execution.current_step),
            execution_id: execution.execution_id.clone(),
            step_number: execution.current_step,
            fencing_token,
            state: execution.state.clone(),
            state_digest: digest,
        })
    }

    /// Verifies the cryptographic digest of this checkpoint.
    pub fn verify_digest(&self) -> Result<(), CheckpointError> {
        let state_repr = format!("{:?}", self.state);
        let preimage = format!(
            "{}:{}:{}:{}",
            self.execution_id, self.step_number, self.fencing_token, state_repr
        );
        let computed = ContentDigest::of_bytes(preimage.as_bytes()).to_hex();

        if computed != self.state_digest {
            return Err(CheckpointError::CorruptedDigest {
                expected: self.state_digest.clone(),
                actual: computed,
            });
        }
        Ok(())
    }
}
