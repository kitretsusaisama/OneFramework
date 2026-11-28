pub mod artifact_descriptor;
pub mod release_manifest;
pub mod signature_set;

pub use artifact_descriptor::ArtifactDescriptor;
pub use release_manifest::{
    validate_sha256, DependencyDescriptor, EvidenceReference, MigrationCompatibility,
    ReleaseManifest, RELEASE_MANIFEST_SCHEMA_V1, RELEASE_MANIFEST_SCHEMA_V2,
    RELEASE_MANIFEST_SCHEMA_V3,
};
pub use signature_set::{ReleaseSignature, SignatureSet};
