//! Kelson release & trust: release manifests, artifact verification,
//! compatibility, signatures, and provenance.

pub mod compatibility;
pub mod manifest;
pub mod provenance;
pub mod sbom;
pub mod signing;
pub mod trust_root;

pub use compatibility::{
    CompatibilityEngine, CompatibilityMode, CompatibilityStatus, MigrationChecker, MigrationPhase,
    MigrationStep, SchemaCompatibilityChecker, SchemaDefinition, SchemaEvolutionError,
    SecurityAdvisoryBlock, VersionCompatibilityRule, VersionMatrix,
};
pub use manifest::{
    ArtifactDescriptor, DependencyDescriptor, EvidenceReference, MigrationCompatibility,
    ReleaseManifest, ReleaseSignature, SignatureSet, RELEASE_MANIFEST_SCHEMA_V1,
    RELEASE_MANIFEST_SCHEMA_V2, RELEASE_MANIFEST_SCHEMA_V3,
};
pub use provenance::{
    AttestationVerifier, InTotoStatement, ProvenanceSubject, SlsaBuilder, SlsaPredicate, SlsaRecipe,
};
pub use signing::{InMemoryKeyProvider, KeyProvider, PublicKey, SignatureVerifier, Signer};
pub use trust_root::{
    ArtifactProvenanceVerifier, AttestationError, KeyRevocationEntry, KeyRevocationList, KeyStatus,
    PinnedKey, SignedKeyRevocationList, TrustRoot,
};

pub use sbom::{
    verify_sbom_and_scan, vulnerability_scan_signing_bytes, SbomAudit, SbomPolicy, SbomPolicyError,
    SignedVulnerabilityScanReport, UnknownLicensePolicy, VulnerabilityException,
    VulnerabilityFinding, VulnerabilityScanReport, VulnerabilitySeverity,
};
