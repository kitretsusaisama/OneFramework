//! KELSA encrypted artifact format and cryptographic primitives.
//!
//! This module deliberately does not implement KMS calls, host trust, HTTP,
//! storage, release authority or database access. Those belong to existing
//! contract/adapter/runtime-control owners.

pub mod aad;
#[cfg(not(target_arch = "wasm32"))]
pub mod chunked_aead;
pub mod error;
pub mod format;
pub mod key_provider;
pub mod manifest;
pub mod policy;
pub mod secure_buffer;

pub use aad::encode_aad;
#[cfg(not(target_arch = "wasm32"))]
pub use chunked_aead::{decrypt_bytes, decrypt_reader, encrypt_reader, ArtifactCryptoSummary};
pub use error::ArtifactCryptoError;
pub use key_provider::{
    ArtifactKeyContext, ArtifactKeyProvider, GeneratedArtifactKey, WrappedDataKey,
};
pub use manifest::ArtifactEncryptionManifestV1;
pub use policy::{ArtifactCryptoPolicy, PROFILE_AES256_GCM_CHUNKED_V1};
pub use secure_buffer::{ArtifactKey, ArtifactPlaintext};
