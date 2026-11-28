//! Error contracts, codes, categories, and unified error handling.

pub mod classification;
pub mod code;
pub mod context;

pub use classification::{ErrorCategory, Retryability, Severity};
pub use context::{AppError, PublicError};
