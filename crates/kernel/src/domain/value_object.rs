//! ValueObject trait and validation contracts.

use crate::error::AppError;

/// A Value Object is an immutable conceptual whole defined strictly by its attributes.
pub trait ValueObject: Clone + PartialEq + Eq + Send + Sync {
    /// Validate that the value object invariants hold.
    fn validate(&self) -> Result<(), AppError>;
}
