use kernel::identity::GenerationId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivationPhase {
    Initial,
    Prepared,
    Committed,
    Aborted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivationRequest {
    pub generation_id: GenerationId,
    pub target_revision: String,
    pub initiated_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivationResponse {
    pub generation_id: GenerationId,
    pub phase: ActivationPhase,
    pub accepted: bool,
    pub reason: Option<String>,
}

pub struct ActivationProtocol;

impl ActivationProtocol {
    pub fn prepare(request: &ActivationRequest) -> ActivationResponse {
        ActivationResponse {
            generation_id: request.generation_id,
            phase: ActivationPhase::Prepared,
            accepted: true,
            reason: None,
        }
    }

    pub fn commit(generation_id: GenerationId) -> ActivationResponse {
        ActivationResponse {
            generation_id,
            phase: ActivationPhase::Committed,
            accepted: true,
            reason: None,
        }
    }

    pub fn abort(generation_id: GenerationId, reason: impl Into<String>) -> ActivationResponse {
        ActivationResponse {
            generation_id,
            phase: ActivationPhase::Aborted,
            accepted: false,
            reason: Some(reason.into()),
        }
    }
}
