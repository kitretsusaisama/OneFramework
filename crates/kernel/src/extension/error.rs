//! Typed domain error model for KELSON Extension Ecosystem (P18.1).

use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtensionError {
    ExtensionNotFound(String),
    PublisherNotFound(String),
    PublisherRevoked(String),
    InvalidManifest(String),
    IncompatibleAbi {
        expected: u32,
        actual: u32,
    },
    PermissionDenied {
        capability: String,
        reason: String,
    },
    HostEscapeAttempt(String),
    ResourceLimitExceeded {
        resource: String,
        limit: u64,
        requested: u64,
    },
    CyclicDependency(String),
    DependencyResolutionFailed(String),
    InvalidStateTransition {
        from: String,
        to: String,
    },
    Quarantined(String),
    SignatureVerificationFailed(String),
    ExecutionError(String),
}

impl fmt::Display for ExtensionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ExtensionNotFound(s) => write!(f, "Extension not found: {}", s),
            Self::PublisherNotFound(s) => write!(f, "Publisher not found: {}", s),
            Self::PublisherRevoked(s) => write!(f, "Publisher is revoked: {}", s),
            Self::InvalidManifest(s) => write!(f, "Invalid extension manifest: {}", s),
            Self::IncompatibleAbi { expected, actual } => {
                write!(
                    f,
                    "Incompatible ABI: expected version {}, found {}",
                    expected, actual
                )
            }
            Self::PermissionDenied { capability, reason } => {
                write!(
                    f,
                    "Permission denied for capability '{}': {}",
                    capability, reason
                )
            }
            Self::HostEscapeAttempt(s) => write!(
                f,
                "Security violation / Host escape attempt detected: {}",
                s
            ),
            Self::ResourceLimitExceeded {
                resource,
                limit,
                requested,
            } => {
                write!(
                    f,
                    "Resource limit exceeded for {}: limit={}, requested={}",
                    resource, limit, requested
                )
            }
            Self::CyclicDependency(s) => write!(f, "Cyclic dependency detected: {}", s),
            Self::DependencyResolutionFailed(s) => write!(f, "Dependency resolution failed: {}", s),
            Self::InvalidStateTransition { from, to } => {
                write!(
                    f,
                    "Invalid extension state transition from {} to {}",
                    from, to
                )
            }
            Self::Quarantined(s) => write!(f, "Extension is quarantined: {}", s),
            Self::SignatureVerificationFailed(s) => {
                write!(f, "Signature verification failed: {}", s)
            }
            Self::ExecutionError(s) => write!(f, "Extension execution error: {}", s),
        }
    }
}

impl std::error::Error for ExtensionError {}
