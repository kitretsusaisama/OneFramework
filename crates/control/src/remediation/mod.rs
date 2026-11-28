//! Operational intelligence, automated remediation, and incident control (P10.12).

pub mod engine;
pub mod error;

pub use engine::{
    RemediationAction, RemediationEngine, RemediationRecord, RemediationSafetyPolicy,
    RemediationSignal,
};
pub use error::RemediationError;
