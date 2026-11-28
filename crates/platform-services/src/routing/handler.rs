//! Route handler abstractions.

use kernel::error::AppError;
use std::future::Future;
use std::pin::Pin;

pub type RouteFuture = Pin<Box<dyn Future<Output = Result<serde_json::Value, AppError>> + Send>>;
pub type RouteHandlerFn = Box<dyn Fn(serde_json::Value) -> RouteFuture + Send + Sync>;
