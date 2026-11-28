//! Errors for the Kelson extension marketplace and distribution engine (P10.6, P10.7).

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum MarketplaceError {
    #[error("Publisher not found: {0}")]
    PublisherNotFound(String),

    #[error("Publisher {publisher_id} is not verified: current state is {state}")]
    PublisherNotVerified {
        publisher_id: String,
        state: String,
    },

    #[error("Publisher {publisher_id} has been revoked: {reason}")]
    PublisherRevoked {
        publisher_id: String,
        reason: String,
    },

    #[error("Extension release {extension_id}:{version} not found")]
    ExtensionNotFound {
        extension_id: String,
        version: String,
    },

    #[error("Extension {extension_id} is quarantined: {reason}")]
    ExtensionQuarantined {
        extension_id: String,
        reason: String,
    },

    #[error("Invalid cryptographic signature for extension: {detail}")]
    InvalidSignature { detail: String },

    #[error("Package digest mismatch: expected {expected}, actual {actual}")]
    PackageDigestMismatch { expected: String, actual: String },

    #[error("Undeclared or prohibited capability: {capability}")]
    CapabilityDenied { capability: String },

    #[error("Extension release {extension_id}:{version} already exists")]
    DuplicateRelease {
        extension_id: String,
        version: String,
    },

    #[error("Incompatible version or ABI: requested {requested}, supported {supported}")]
    VersionIncompatible {
        requested: String,
        supported: String,
    },
}
