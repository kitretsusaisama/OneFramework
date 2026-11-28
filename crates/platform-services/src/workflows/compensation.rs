//! Compensation actions invoked on workflow step failures.

use kernel::error::AppError;
use std::future::Future;
use std::pin::Pin;

pub type CompensationFuture = Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>>;
pub type CompensationFn = Box<dyn Fn() -> CompensationFuture + Send + Sync>;
