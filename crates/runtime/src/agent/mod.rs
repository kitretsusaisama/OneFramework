//! Governed Autonomous Agent Execution and Durable Lifecycle (P13.3).

pub mod checkpoint;
pub mod execution;

pub use checkpoint::{AgentCheckpoint, CheckpointError};
pub use execution::{AgentExecution, AgentExecutionError, AgentExecutionState};
