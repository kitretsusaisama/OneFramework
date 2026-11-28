//! AI model/tool package artifacts use the exact same release trust contract.
mod common;

use common::{key, manifest, pin, sign};
use release::trust_root::{ArtifactProvenanceVerifier, AttestationError, TrustRoot};

#[test]
fn signed_ai_tool_package_is_verified_and_tampering_is_rejected() {
    let signing = key(21);
    let mut trust = TrustRoot::new();
    pin(&mut trust, "ai-publisher", &signing);
    let bytes = b"kelson-wasm-ai-tool-package-bytecode-v1";
    let mut release = manifest(
        "kelson-verified-tools",
        "query_tools.wasm",
        "tools/query_tools.wasm",
        bytes,
    );
    sign(&mut release, "ai-publisher", &signing);
    assert!(ArtifactProvenanceVerifier::verify_release_artifact(
        &release,
        "query_tools.wasm",
        bytes,
        "ai-publisher",
        &trust,
        None,
        None,
    )
    .is_ok());
    assert!(matches!(
        ArtifactProvenanceVerifier::verify_release_artifact(
            &release,
            "query_tools.wasm",
            b"tampered-wasm",
            "ai-publisher",
            &trust,
            None,
            None,
        ),
        Err(AttestationError::DigestMismatch { .. })
    ));
}
