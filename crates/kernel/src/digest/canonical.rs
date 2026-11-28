//! Canonical byte serialization requirement for reproducible hashing.

use super::content::ContentDigest;
use crate::error::AppError;

/// Trait implemented by structures capable of deterministic canonical serialization.
pub trait CanonicalSerialize {
    /// Serializes the entity into canonical bytes without environmental non-determinism.
    fn to_canonical_bytes(&self) -> Result<Vec<u8>, AppError>;

    /// Computes the content digest from canonical serialization.
    fn canonical_digest(&self) -> Result<ContentDigest, AppError> {
        let bytes = self.to_canonical_bytes()?;
        Ok(ContentDigest::of_bytes(&bytes))
    }
}

impl CanonicalSerialize for String {
    fn to_canonical_bytes(&self) -> Result<Vec<u8>, AppError> {
        Ok(self.as_bytes().to_vec())
    }
}

impl CanonicalSerialize for &[u8] {
    fn to_canonical_bytes(&self) -> Result<Vec<u8>, AppError> {
        Ok(self.to_vec())
    }
}
