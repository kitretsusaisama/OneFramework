//! Narrow, zeroizing owners for artifact keys and plaintext staging buffers.

use std::fmt;
use zeroize::Zeroize;

pub struct ArtifactKey([u8; 32]);

impl ArtifactKey {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, super::error::ArtifactCryptoError> {
        let key: [u8; 32] = bytes
            .try_into()
            .map_err(|_| super::error::ArtifactCryptoError::InvalidKey)?;
        Ok(Self(key))
    }

    pub(crate) fn expose(&self) -> &[u8; 32] {
        &self.0
    }
}

impl Drop for ArtifactKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for ArtifactKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ArtifactKey([REDACTED])")
    }
}

pub struct ArtifactPlaintext(Vec<u8>);

impl ArtifactPlaintext {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }
    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Drop for ArtifactPlaintext {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for ArtifactPlaintext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArtifactPlaintext")
            .field("len", &self.0.len())
            .field("bytes", &"[REDACTED]")
            .finish()
    }
}
