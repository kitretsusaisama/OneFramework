//! Infrastructure deployment targets, portable profiles, and environment validation (P10.14).

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Supported target infrastructure environments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TargetPlatform {
    BareMetal,
    Kubernetes,
    AwsEcs,
    LocalContainer,
}

#[derive(Debug, Error, PartialEq, Eq, Clone)]
pub enum InfrastructureError {
    #[error("PostgreSQL version {version} is unsupported (minimum required is {required})")]
    PostgresVersionUnsupported { version: u32, required: u32 },

    #[error("TLS termination is mandatory for production platform '{platform:?}'")]
    TlsRequired { platform: TargetPlatform },

    #[error(
        "Insufficient node memory: detected {available_mb}MB (minimum required is {required_mb}MB)"
    )]
    InsufficientMemory { available_mb: u64, required_mb: u64 },
}

/// Specifications for an independent deployment target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfrastructureSpec {
    pub platform: TargetPlatform,
    pub postgres_version: u32,
    pub redis_available: bool,
    pub tls_enabled: bool,
    pub available_memory_mb: u64,
}

impl InfrastructureSpec {
    pub const MIN_POSTGRES_VERSION: u32 = 16;
    pub const MIN_MEMORY_MB: u64 = 1024;

    /// Validates that target infrastructure satisfies all Kelson enterprise hosting requirements.
    pub fn validate(&self) -> Result<(), InfrastructureError> {
        if self.postgres_version < Self::MIN_POSTGRES_VERSION {
            return Err(InfrastructureError::PostgresVersionUnsupported {
                version: self.postgres_version,
                required: Self::MIN_POSTGRES_VERSION,
            });
        }

        if self.platform != TargetPlatform::LocalContainer && !self.tls_enabled {
            return Err(InfrastructureError::TlsRequired {
                platform: self.platform,
            });
        }

        if self.available_memory_mb < Self::MIN_MEMORY_MB {
            return Err(InfrastructureError::InsufficientMemory {
                available_mb: self.available_memory_mb,
                required_mb: Self::MIN_MEMORY_MB,
            });
        }

        Ok(())
    }
}
