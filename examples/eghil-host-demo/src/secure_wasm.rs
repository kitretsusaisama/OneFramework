//! Host-side bridge that requires attestation-gated decryption before Wasmtime.
//!
//! This API is intentionally dependency-injected: deployments must supply
//! their real KF20/KF21/KF22 authorizer, protected HPKE recipient provider and durable audit
//! writer. The legacy filesystem loader remains a development path until a
//! production provider set is installed and its boot policy explicitly selects
//! this secure entry point.

use eghil_registry::ModuleManifest;
use eghil_runtime_control::{
    decrypt_verified_artifact_hpke, ArtifactEncryptionManifestV1, ArtifactHpkeEnvelope,
    ArtifactHpkeOpener, ArtifactKeyReleaseAuthorizer, ArtifactKeyReleaseRequest,
    ArtifactReleaseAudit, SecureArtifactError,
};
use eghil_wasm::{WasmError, WasmHost, WasmPlugin};

#[derive(Debug)]
pub enum EncryptedWasmLoadError {
    Artifact(SecureArtifactError),
    Wasm(WasmError),
}

impl std::fmt::Display for EncryptedWasmLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Artifact(error) => write!(f, "secure artifact load refused: {error}"),
            Self::Wasm(error) => write!(f, "decrypted WASM module failed validation: {error}"),
        }
    }
}

impl std::error::Error for EncryptedWasmLoadError {}

/// Production recipient-side loader. Startup and hot activation must share
/// this exact preparation function; the HPKE opener keeps recipient private
/// material inside its protected provider boundary.
pub async fn prepare_encrypted_wasm_hpke<A, H, L>(
    host: &WasmHost,
    authorizer: &A,
    hpke_opener: &H,
    audit: &L,
    request: &ArtifactKeyReleaseRequest,
    encryption: &ArtifactEncryptionManifestV1,
    envelope: &ArtifactHpkeEnvelope,
    ciphertext: &[u8],
    sidecar: &ModuleManifest,
    max_plaintext_bytes: u64,
) -> Result<WasmPlugin, EncryptedWasmLoadError>
where
    A: ArtifactKeyReleaseAuthorizer,
    H: ArtifactHpkeOpener,
    L: ArtifactReleaseAudit,
{
    let plaintext = decrypt_verified_artifact_hpke(
        authorizer,
        hpke_opener,
        audit,
        request,
        encryption,
        envelope,
        ciphertext,
        max_plaintext_bytes,
    )
    .await
    .map_err(EncryptedWasmLoadError::Artifact)?;

    host.prepare(plaintext.as_slice(), sidecar)
        .map_err(EncryptedWasmLoadError::Wasm)
}
