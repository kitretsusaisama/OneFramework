//! This package is expected to fail `cargo check`; the runner captures the
//! diagnostic rather than compiling it as part of a green suite.
include!(concat!(env!("OUT_DIR"), "/kelson_managed.rs"));
