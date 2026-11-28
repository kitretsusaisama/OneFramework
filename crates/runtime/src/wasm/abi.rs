//! ABI Version Negotiation and Compatibility Registry (P18.4).

use kernel::extension::ExtensionError;
use serde::{Deserialize, Serialize};

/// Range of supported host WebAssembly ABI versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbiCompatibilityRange {
    pub min_supported: u32,
    pub max_supported: u32,
    pub current: u32,
}

impl Default for AbiCompatibilityRange {
    fn default() -> Self {
        Self {
            min_supported: 1,
            max_supported: 1,
            current: 1,
        }
    }
}

/// Registry and negotiation engine for host ABI and component compatibility.
pub struct AbiCompatibilityRegistry {
    range: AbiCompatibilityRange,
}

impl AbiCompatibilityRegistry {
    pub fn new(range: AbiCompatibilityRange) -> Self {
        Self { range }
    }

    /// Negotiate an agreeable ABI version between the host and extension.
    /// Fails closed if the extension's ABI falls outside the supported range.
    pub fn negotiate_abi(&self, extension_abi: u32) -> Result<u32, ExtensionError> {
        if extension_abi < self.range.min_supported || extension_abi > self.range.max_supported {
            return Err(ExtensionError::IncompatibleAbi {
                expected: self.range.current,
                actual: extension_abi,
            });
        }
        Ok(extension_abi)
    }

    /// Check if moving between two ABI versions represents a breaking change.
    pub fn is_breaking_change(&self, from_abi: u32, to_abi: u32) -> bool {
        from_abi != to_abi
    }
}

impl Default for AbiCompatibilityRegistry {
    fn default() -> Self {
        Self::new(AbiCompatibilityRange::default())
    }
}
