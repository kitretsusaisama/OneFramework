use super::fencing_token::FencingToken;
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum FencingError {
    #[error("Stale writer rejected: token epoch {token_epoch} is not newer than current epoch {current_epoch}")]
    StaleWriter {
        token_epoch: u64,
        current_epoch: u64,
    },
}

#[derive(Debug, Clone)]
pub struct StaleWriterGuard {
    current_token: FencingToken,
}

impl StaleWriterGuard {
    pub fn new(initial_token: FencingToken) -> Self {
        Self {
            current_token: initial_token,
        }
    }

    pub fn current_token(&self) -> FencingToken {
        self.current_token
    }

    pub fn validate_and_advance(&mut self, candidate: FencingToken) -> Result<(), FencingError> {
        if candidate.is_newer_than(&self.current_token) {
            self.current_token = candidate;
            Ok(())
        } else {
            Err(FencingError::StaleWriter {
                token_epoch: candidate.epoch,
                current_epoch: self.current_token.epoch,
            })
        }
    }
}
