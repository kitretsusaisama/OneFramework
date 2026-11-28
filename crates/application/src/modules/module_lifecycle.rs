//! Module initialization, boot, and shutdown phases.

use kernel::error::AppError;

pub trait ModuleLifecycle: Send + Sync {
    fn initialize(&self) -> Result<(), AppError> {
        Ok(())
    }

    fn boot(&self) -> Result<(), AppError> {
        Ok(())
    }

    fn shutdown(&self) -> Result<(), AppError> {
        Ok(())
    }
}
