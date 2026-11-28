//! Central KELSA crypto profile limits; provider/network policy lives elsewhere.

use super::error::ArtifactCryptoError;
use super::format::{MAX_CHUNK_SIZE, MAX_PLAINTEXT_SIZE, MIN_CHUNK_SIZE};

pub const PROFILE_AES256_GCM_CHUNKED_V1: &str = "kelson.aes-256-gcm.chunked.v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArtifactCryptoPolicy {
    pub max_plaintext_bytes: u64,
    pub min_chunk_bytes: u32,
    pub max_chunk_bytes: u32,
}

impl Default for ArtifactCryptoPolicy {
    fn default() -> Self {
        Self {
            max_plaintext_bytes: MAX_PLAINTEXT_SIZE,
            min_chunk_bytes: MIN_CHUNK_SIZE,
            max_chunk_bytes: MAX_CHUNK_SIZE,
        }
    }
}

impl ArtifactCryptoPolicy {
    pub fn validate(&self, size: u64, chunk_size: u32) -> Result<(), ArtifactCryptoError> {
        if self.max_plaintext_bytes == 0
            || self.max_plaintext_bytes > MAX_PLAINTEXT_SIZE
            || self.min_chunk_bytes < MIN_CHUNK_SIZE
            || self.max_chunk_bytes > MAX_CHUNK_SIZE
            || self.min_chunk_bytes > self.max_chunk_bytes
            || size == 0
            || size > self.max_plaintext_bytes
            || chunk_size < self.min_chunk_bytes
            || chunk_size > self.max_chunk_bytes
        {
            return Err(ArtifactCryptoError::InvalidBounds);
        }
        Ok(())
    }
}
