//! The out-of-tree proof crate (W18, ADR 0031 §4).
//!
//! The boot assertions live in `tests/boots.rs` and run from this crate's
//! own manifest, which names the facade and nothing else. `cargo xtask
//! host-fixture` scans the sources and runs the tests.
