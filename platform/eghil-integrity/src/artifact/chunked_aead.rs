//! Bounded streaming AES-256-GCM encryption for immutable KELSA artifacts.
//!
//! Decryption writes authenticated chunks to a caller-owned staging sink. The
//! caller MUST discard that sink on any error and publish it only after this
//! function returns `Ok`; a later chunk failure cannot roll back bytes already
//! written to a generic `Write` implementation.

use aes_gcm::aead::{AeadInPlace, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use ring::rand::{SecureRandom, SystemRandom};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read, Write};
use zeroize::{Zeroize, Zeroizing};

use super::error::ArtifactCryptoError;
use super::format::{Header, HEADER_LEN, MAX_PLAINTEXT_SIZE, TAG_LEN};
use super::secure_buffer::{ArtifactKey, ArtifactPlaintext};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactCryptoSummary {
    pub plaintext_sha256: [u8; 32],
    pub ciphertext_sha256: [u8; 32],
    pub plaintext_size: u64,
    pub ciphertext_size: u64,
    pub chunk_size: u32,
    pub chunk_count: u64,
}

fn make_nonce(prefix: &[u8; 8], index: u32) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[..8].copy_from_slice(prefix);
    nonce[8..].copy_from_slice(&index.to_be_bytes());
    nonce
}

fn make_chunk_aad(context: &[u8], index: u32, plain_len: u32, total: u64) -> Vec<u8> {
    let mut aad = Vec::with_capacity(context.len() + 16);
    aad.extend_from_slice(b"KELSON-KELSA-CHUNK\0");
    aad.extend_from_slice(&(context.len() as u32).to_be_bytes());
    aad.extend_from_slice(context);
    aad.extend_from_slice(&index.to_be_bytes());
    aad.extend_from_slice(&plain_len.to_be_bytes());
    aad.extend_from_slice(&total.to_be_bytes());
    aad
}

/// Encrypt exactly `plaintext_size` bytes, rejecting a short or overlong input.
/// The reader must be a finite immutable object source: a final one-byte read
/// detects overlong input and is not suitable for an open-ended network stream.
/// A fresh DEK must be used for every new artifact encryption operation.
pub fn encrypt_reader<R: Read, W: Write>(
    mut input: R,
    mut output: W,
    key: &ArtifactKey,
    context: &[u8],
    plaintext_size: u64,
    chunk_size: u32,
) -> Result<ArtifactCryptoSummary, ArtifactCryptoError> {
    if plaintext_size == 0
        || plaintext_size > MAX_PLAINTEXT_SIZE
        || chunk_size < 16 * 1024
        || chunk_size > 4 * 1024 * 1024
        || context.is_empty()
        || context.len() > 4096
    {
        return Err(ArtifactCryptoError::InvalidBounds);
    }
    let mut prefix = [0u8; 8];
    SystemRandom::new()
        .fill(&mut prefix)
        .map_err(|_| ArtifactCryptoError::RandomUnavailable)?;
    let header = Header {
        chunk_size,
        plaintext_size,
        nonce_prefix: prefix,
    };
    let header_bytes = header.encode()?;
    let cipher =
        Aes256Gcm::new_from_slice(key.expose()).map_err(|_| ArtifactCryptoError::InvalidKey)?;
    let mut plain_hash = Sha256::new();
    let mut cipher_hash = Sha256::new();
    output.write_all(&header_bytes)?;
    cipher_hash.update(header_bytes);
    let mut remaining = plaintext_size;
    let mut chunk_index = 0u32;
    let mut buffer = Zeroizing::new(vec![0u8; chunk_size as usize]);
    while remaining > 0 {
        let length = remaining.min(chunk_size as u64) as usize;
        input
            .read_exact(&mut buffer[..length])
            .map_err(|_| ArtifactCryptoError::Truncated)?;
        plain_hash.update(&buffer[..length]);
        let nonce_bytes = make_nonce(&prefix, chunk_index);
        let aad = make_chunk_aad(context, chunk_index, length as u32, plaintext_size);
        let mut encrypted = Zeroizing::new(buffer[..length].to_vec());
        cipher
            .encrypt_in_place(Nonce::from_slice(&nonce_bytes), &aad, &mut *encrypted)
            .map_err(|_| ArtifactCryptoError::AuthenticationFailed)?;
        let frame_len =
            u32::try_from(encrypted.len()).map_err(|_| ArtifactCryptoError::InvalidBounds)?;
        output.write_all(&frame_len.to_be_bytes())?;
        output.write_all(&encrypted)?;
        cipher_hash.update(frame_len.to_be_bytes());
        cipher_hash.update(&encrypted);
        buffer[..length].zeroize();
        remaining -= length as u64;
        chunk_index = chunk_index
            .checked_add(1)
            .ok_or(ArtifactCryptoError::InvalidBounds)?;
    }
    let mut extra = [0u8; 1];
    if input
        .read(&mut extra)
        .map_err(|_| ArtifactCryptoError::Io)?
        != 0
    {
        return Err(ArtifactCryptoError::TrailingData);
    }
    output.flush()?;
    let metadata_size = (HEADER_LEN as u64)
        .checked_add(plaintext_size)
        .and_then(|size| size.checked_add(chunk_index as u64 * (4 + TAG_LEN as u64)))
        .ok_or(ArtifactCryptoError::InvalidBounds)?;
    Ok(ArtifactCryptoSummary {
        plaintext_sha256: plain_hash.finalize().into(),
        ciphertext_sha256: cipher_hash.finalize().into(),
        plaintext_size,
        ciphertext_size: metadata_size,
        chunk_size,
        chunk_count: chunk_index as u64,
    })
}

/// Decrypt into an unpublished staging sink. Authentication is checked per
/// chunk; the caller must atomically publish only after complete success and
/// digest comparison with the signed release manifest.
pub fn decrypt_reader<R: Read, W: Write>(
    mut input: R,
    mut output: W,
    key: &ArtifactKey,
    context: &[u8],
    max_plaintext_size: u64,
) -> Result<ArtifactCryptoSummary, ArtifactCryptoError> {
    let mut header_bytes = [0u8; HEADER_LEN];
    input
        .read_exact(&mut header_bytes)
        .map_err(|_| ArtifactCryptoError::Truncated)?;
    let header = Header::decode(&header_bytes)?;
    if header.plaintext_size > max_plaintext_size || context.is_empty() || context.len() > 4096 {
        return Err(ArtifactCryptoError::InvalidBounds);
    }
    let cipher =
        Aes256Gcm::new_from_slice(key.expose()).map_err(|_| ArtifactCryptoError::InvalidKey)?;
    let mut plain_hash = Sha256::new();
    let mut cipher_hash = Sha256::new();
    cipher_hash.update(header_bytes);
    let mut remaining = header.plaintext_size;
    let mut chunk_index = 0u32;
    let mut ciphertext_size = HEADER_LEN as u64;
    while remaining > 0 {
        let plain_len = remaining.min(header.chunk_size as u64) as usize;
        let mut frame_len_bytes = [0u8; 4];
        input
            .read_exact(&mut frame_len_bytes)
            .map_err(|_| ArtifactCryptoError::Truncated)?;
        let frame_len = u32::from_be_bytes(frame_len_bytes) as usize;
        if frame_len != plain_len + TAG_LEN {
            return Err(ArtifactCryptoError::InvalidFormat);
        }
        let mut frame = Zeroizing::new(vec![0u8; frame_len]);
        input
            .read_exact(&mut frame)
            .map_err(|_| ArtifactCryptoError::Truncated)?;
        cipher_hash.update(frame_len_bytes);
        cipher_hash.update(&frame);
        ciphertext_size = ciphertext_size.saturating_add(4 + frame_len as u64);
        let nonce_bytes = make_nonce(&header.nonce_prefix, chunk_index);
        let aad = make_chunk_aad(
            context,
            chunk_index,
            plain_len as u32,
            header.plaintext_size,
        );
        cipher
            .decrypt_in_place(Nonce::from_slice(&nonce_bytes), &aad, &mut *frame)
            .map_err(|_| ArtifactCryptoError::AuthenticationFailed)?;
        plain_hash.update(&frame);
        output.write_all(&frame)?;
        remaining -= plain_len as u64;
        chunk_index = chunk_index
            .checked_add(1)
            .ok_or(ArtifactCryptoError::InvalidBounds)?;
    }
    let mut extra = [0u8; 1];
    if input
        .read(&mut extra)
        .map_err(|_| ArtifactCryptoError::Io)?
        != 0
    {
        return Err(ArtifactCryptoError::TrailingData);
    }
    output.flush()?;
    let summary = ArtifactCryptoSummary {
        plaintext_sha256: plain_hash.finalize().into(),
        ciphertext_sha256: cipher_hash.finalize().into(),
        plaintext_size: header.plaintext_size,
        ciphertext_size,
        chunk_size: header.chunk_size,
        chunk_count: chunk_index as u64,
    };
    Ok(summary)
}

/// Bounded in-memory convenience API for runtimes such as Wasmtime that
/// currently require a contiguous module byte slice. The returned owner wipes
/// its allocation on drop. Production callers must enforce this bounded size
/// and keep the value only until compilation/prepare completes.
pub fn decrypt_bytes(
    ciphertext: &[u8],
    key: &ArtifactKey,
    context: &[u8],
    max_plaintext_size: u64,
) -> Result<(ArtifactCryptoSummary, ArtifactPlaintext), ArtifactCryptoError> {
    let mut plaintext = Zeroizing::new(Vec::new());
    let summary = decrypt_reader(
        Cursor::new(ciphertext),
        &mut *plaintext,
        key,
        context,
        max_plaintext_size,
    )?;
    // Move the verified bytes out only after every chunk, the trailing-data
    // check and output flush have succeeded. On every earlier error the
    // Zeroizing guard wipes any authenticated prefix already decrypted.
    let plaintext = std::mem::take(&mut *plaintext);
    Ok((summary, ArtifactPlaintext::new(plaintext)))
}
