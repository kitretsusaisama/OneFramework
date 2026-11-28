//! Build planning and evidence primitives for Kelson.
//!
//! This crate deliberately separates *planning* from *measurement*. Semantic
//! classification can tell a caller whether a path is expected to require a
//! native build; only an operating-system process observer may produce measured
//! compiler invocation evidence. Unsupported observers return `NOT_RUN` rather
//! than manufacturing a zero count.

pub mod graph;
pub mod planner;
pub mod trace;
