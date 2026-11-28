//! Route filter / middleware trait.

use kernel::error::AppError;
use std::future::Future;
use std::pin::Pin;

pub type FilterFuture = Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>>;
pub type FilterFn = Box<dyn Fn(&str, &serde_json::Value) -> FilterFuture + Send + Sync>;
