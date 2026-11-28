//! The fixture crate surface: the generated wrapper is the only integration
//! point between the import-free user source and the framework.
include!(concat!(env!("OUT_DIR"), "/kelson_managed.rs"));
