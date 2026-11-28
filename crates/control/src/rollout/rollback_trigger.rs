use kernel::identity::GenerationId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RollbackTrigger {
    pub target_generation: GenerationId,
    pub previous_stable_generation: GenerationId,
    pub reason: String,
}

impl RollbackTrigger {
    pub fn new(
        target_generation: GenerationId,
        previous_stable_generation: GenerationId,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            target_generation,
            previous_stable_generation,
            reason: reason.into(),
        }
    }
}
