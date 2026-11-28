//! Provider capability descriptors and operational profiles (P16.1).

use super::identity::ProviderId;
use serde::{Deserialize, Serialize};

/// Target processor architecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HardwareArchitecture {
    X86_64,
    Aarch64,
    Armv7,
}

/// Execution environment abstraction for a workload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ComputeKind {
    Container,
    MicroVM,
    BareMetalProcess,
    WasmModule,
}

/// Data consistency model guaranteed by the infrastructure provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ConsistencyModel {
    StronglyConsistent,
    ReadAfterWrite,
    Eventual,
}

/// Hardware-backed security and attestation tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HardwareSecurityLevel {
    None,
    Tpm2,
    SecureEnclave,
    ConfidentialCompute,
}

/// Rich, capability-aware descriptor exposing genuine provider semantics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCapabilityProfile {
    pub provider_id: ProviderId,
    pub supported_architectures: Vec<HardwareArchitecture>,
    pub supported_compute_kinds: Vec<ComputeKind>,
    pub supported_operations: Vec<String>,
    pub consistency: ConsistencyModel,
    pub offline_tolerant: bool,
    pub hardware_security: HardwareSecurityLevel,
}

impl ProviderCapabilityProfile {
    pub fn supports_architecture(&self, arch: HardwareArchitecture) -> bool {
        self.supported_architectures.contains(&arch)
    }

    pub fn supports_compute_kind(&self, kind: ComputeKind) -> bool {
        self.supported_compute_kinds.contains(&kind)
    }

    pub fn supports_operation(&self, operation: &str) -> bool {
        self.supported_operations.iter().any(|op| op == operation)
    }
}
