//! KELSA v1 fixed header and parser bounds.

use super::error::ArtifactCryptoError;

pub const MAGIC: &[u8; 8] = b"KELSA\0\0\x01";
pub const HEADER_LEN: usize = 8 + 4 + 8 + 8;
pub const TAG_LEN: usize = 16;
pub const MIN_CHUNK_SIZE: u32 = 16 * 1024;
pub const MAX_CHUNK_SIZE: u32 = 4 * 1024 * 1024;
pub const MAX_PLAINTEXT_SIZE: u64 = 512 * 1024 * 1024;
pub const MAX_CHUNKS: u64 = u32::MAX as u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub chunk_size: u32,
    pub plaintext_size: u64,
    pub nonce_prefix: [u8; 8],
}

impl Header {
    pub fn encode(&self) -> Result<[u8; HEADER_LEN], ArtifactCryptoError> {
        if !(MIN_CHUNK_SIZE..=MAX_CHUNK_SIZE).contains(&self.chunk_size)
            || self.plaintext_size == 0
            || self.plaintext_size > MAX_PLAINTEXT_SIZE
        {
            return Err(ArtifactCryptoError::InvalidBounds);
        }
        let chunks = self.plaintext_size.div_ceil(self.chunk_size as u64);
        if chunks == 0 || chunks > MAX_CHUNKS {
            return Err(ArtifactCryptoError::InvalidBounds);
        }
        let mut out = [0u8; HEADER_LEN];
        out[..8].copy_from_slice(MAGIC);
        out[8..12].copy_from_slice(&self.chunk_size.to_be_bytes());
        out[12..20].copy_from_slice(&self.plaintext_size.to_be_bytes());
        out[20..28].copy_from_slice(&self.nonce_prefix);
        Ok(out)
    }

    pub fn decode(bytes: &[u8; HEADER_LEN]) -> Result<Self, ArtifactCryptoError> {
        if &bytes[..8] != MAGIC {
            return Err(ArtifactCryptoError::UnsupportedVersion);
        }
        let chunk_size = u32::from_be_bytes(
            bytes[8..12]
                .try_into()
                .map_err(|_| ArtifactCryptoError::InvalidFormat)?,
        );
        let plaintext_size = u64::from_be_bytes(
            bytes[12..20]
                .try_into()
                .map_err(|_| ArtifactCryptoError::InvalidFormat)?,
        );
        let nonce_prefix = bytes[20..28]
            .try_into()
            .map_err(|_| ArtifactCryptoError::InvalidFormat)?;
        let header = Self {
            chunk_size,
            plaintext_size,
            nonce_prefix,
        };
        let _ = header.encode()?;
        Ok(header)
    }
}
