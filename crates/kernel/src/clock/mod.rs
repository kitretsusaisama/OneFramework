//! Clocks and monotonic timing abstractions.

pub mod monotonic;

pub use monotonic::{Clock, MonotonicInstant, SystemClock};
