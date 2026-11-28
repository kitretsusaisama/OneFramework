use kernel::identity::GenerationId;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutoverState {
    Idle,
    DrainingOldGeneration,
    RoutingToNewGeneration,
    Complete,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CutoverError {
    #[error("cutover cannot begin from state {0:?}")]
    InvalidStartState(CutoverState),
    #[error("candidate generation is missing")]
    MissingCandidate,
    #[error("cutover cannot finalize from state {0:?}; drain must reach zero first")]
    DrainNotComplete(CutoverState),
}

#[derive(Debug, Clone)]
pub struct CutoverCoordinator {
    pub active_generation: GenerationId,
    pub next_generation: Option<GenerationId>,
    pub drain_timeout: Duration,
    pub state: CutoverState,
}

impl CutoverCoordinator {
    pub fn new(active_generation: GenerationId, drain_timeout: Duration) -> Self {
        Self {
            active_generation,
            next_generation: None,
            drain_timeout,
            state: CutoverState::Idle,
        }
    }

    pub fn begin_cutover(&mut self, next: GenerationId) -> Result<(), CutoverError> {
        if self.state != CutoverState::Idle {
            return Err(CutoverError::InvalidStartState(self.state));
        }
        if next == self.active_generation {
            return Err(CutoverError::MissingCandidate);
        }
        self.next_generation = Some(next);
        self.state = CutoverState::DrainingOldGeneration;
        Ok(())
    }

    /// Evaluates a lease-count snapshot and elapsed time. Only an actual zero
    /// count advances the state. Timeout is a failed cutover, never permission
    /// to route while old-generation work is still executing.
    ///
    /// The caller must obtain `in_flight` from the generation registry after
    /// admission to the old generation has been closed. This coordinator does
    /// not itself close ingress and cannot independently prove that the count
    /// is authoritative.
    pub fn drain_tick(&mut self, in_flight: usize, elapsed: Duration) -> bool {
        if self.state != CutoverState::DrainingOldGeneration {
            return false;
        }
        if in_flight == 0 {
            self.state = CutoverState::RoutingToNewGeneration;
            return true;
        }
        if elapsed >= self.drain_timeout {
            self.state = CutoverState::Failed;
        }
        false
    }

    pub fn is_draining(&self) -> bool {
        self.state == CutoverState::DrainingOldGeneration
    }

    pub fn is_complete(&self) -> bool {
        self.state == CutoverState::Complete
    }

    /// Finalization is guarded by the verified zero-lease transition. Calling
    /// this early or after timeout leaves the active generation unchanged.
    pub fn finalize(&mut self) -> Result<(), CutoverError> {
        if self.state != CutoverState::RoutingToNewGeneration {
            return Err(CutoverError::DrainNotComplete(self.state));
        }
        let next = self
            .next_generation
            .take()
            .ok_or(CutoverError::MissingCandidate)?;
        self.active_generation = next;
        self.state = CutoverState::Complete;
        Ok(())
    }
}
