//! Sync-port async bridge — delegates to [`eghil_adapter_kit::bridge::block_on`]
//! (`P5.1.2` / ADR-0049: dedicated Tokio bridge thread, safe on all Tokio runtime flavors).

pub use eghil_adapter_kit::bridge::block_on;
