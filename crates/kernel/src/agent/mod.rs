//! Enterprise Autonomous Agent Identity and Delegated Authority Primitives (P13.3).

pub mod delegation;

pub use delegation::{AgentIdentity, DelegationError, DelegationGrant, DelegationGrantResolver};
