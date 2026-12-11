//! One home for the boxed-future vocabulary (P2 resolution C14).

use std::future::Future;
use std::pin::Pin;

/// Heap-allocated, `Send`-bound future with an explicit lifetime.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
