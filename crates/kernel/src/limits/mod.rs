//! Resource kinds, limits, and budget enforcement contracts.

pub mod budget;
pub mod resource;

pub use budget::ResourceBudget;
pub use resource::ResourceKind;
