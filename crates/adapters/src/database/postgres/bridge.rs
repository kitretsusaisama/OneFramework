//! Sync-port async bridge — delegates to [`keel_adapter_kit::bridge::block_on`]
//! (`P5.1.2` / ADR-0049: dedicated Tokio bridge thread, safe on all Tokio runtime flavors).

pub use keel_adapter_kit::bridge::block_on;
