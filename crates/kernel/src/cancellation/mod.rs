//! Cooperative cancellation primitives.

pub mod token;

pub use token::{CancellationCallbackPanic, CancellationToken};
