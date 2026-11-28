//! Fixture crate surface. The generated wrapper is included at the crate root;
//! the user's multi-file tree is included by the wrapper, unchanged.
include!(concat!(env!("OUT_DIR"), "/kelson_managed.rs"));
