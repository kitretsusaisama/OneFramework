//! WebAssembly engine abstraction backed by Wasmtime.

use super::resource_limits::WasmResourceLimits;
use kernel::error::AppError;
use wasmtime::{Config, Engine};

/// Central WebAssembly engine managing compilation and execution configurations.
pub struct WasmEngine {
    engine: Engine,
    limits: WasmResourceLimits,
}

impl WasmEngine {
    /// Creates a new sandboxed WasmEngine with security-hardened defaults.
    pub fn new(limits: WasmResourceLimits) -> Result<Self, AppError> {
        let mut config = Config::new();
        config.cranelift_opt_level(wasmtime::OptLevel::Speed);
        config.consume_fuel(true);

        let engine = Engine::new(&config).map_err(|e| {
            AppError::internal(format!("Failed to initialize Wasmtime engine: {e}"))
        })?;

        Ok(Self { engine, limits })
    }

    /// Access to the underlying wasmtime Engine.
    pub fn inner(&self) -> &Engine {
        &self.engine
    }

    /// Limits configured for this engine.
    pub fn limits(&self) -> &WasmResourceLimits {
        &self.limits
    }
}
