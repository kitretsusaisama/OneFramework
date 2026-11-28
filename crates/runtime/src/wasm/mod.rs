//! WebAssembly runtime engine, isolation sandbox, and host interfaces.

pub mod abi;
pub mod engine;
pub mod governance;
pub mod host_api;
pub mod host_call;
pub mod resource_limits;
pub mod sandbox;

pub use abi::{AbiCompatibilityRange, AbiCompatibilityRegistry};
pub use engine::WasmEngine;
pub use host_call::HostCallMediator;
pub use governance::{
    ExtensionGovernanceEngine, ExtensionGovernanceError, ExtensionManifest, ValidatedExtension,
    CURRENT_HOST_ABI_VERSION,
};
pub use host_api::HostApi;
pub use resource_limits::WasmResourceLimits;
pub use sandbox::{WasmGuestContext, WasmSandbox};
