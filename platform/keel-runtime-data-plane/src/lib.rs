//! The Kelson runtime **data plane** (ADR 0028 / D-90, implementing root ADR
//! 0015 in this workspace).
//!
//! This crate owns the pinned runtime view: what one request actually ran on.
//! [`RuntimeSnapshot`] is one coherent, immutable generation — routes,
//! configuration, feature flags, authorization policy and loaded module
//! artifact digests, hashed together — and [`SnapshotCell`] is the single place
//! a generation becomes active.
//!
//! It is topology class `foundation` (ADR 0024) on purpose: `keel-context` is
//! `foundation` too, and the pin-once invariant needs the generation to sit on
//! `ExecutionContext`, so the snapshot type must be reachable from there. A
//! foundation crate may depend only on foundation, which is why configuration
//! and registry state arrive as the value types [`ConfigRevision`],
//! [`RouteRevision`] and [`ModulePins`] rather than as imports of
//! `keel-configuration` or `keel-registry`. Projecting the real types into
//! these fields is the control plane's job — see `keel-runtime-control`.
//!
//! Component revisions are preserved and exported, never collapsed into
//! [`Generation`]: root ADR 0015 §1 forbids discarding them, and "did routes
//! move, or did policy?" is a question only the separate revisions can answer.
//!
//! Nothing here mutates a registry, reads a file or performs I/O. Preparation
//! and journaling live in the control plane; the data plane's only publication
//! primitive is the compare-and-set swap in [`SnapshotCell::publish`].

pub mod bundle;
pub mod cell;
pub mod snapshot;

pub use bundle::ServingBundle;
pub use cell::{PinGuard, PublishError, RetiredGeneration, SnapshotCell};
pub use snapshot::{
    ConfigRevision, Generation, ModulePins, RouteRevision, RuntimeSnapshot, SnapshotError,
    SnapshotHash, MAX_DRAIN_SECONDS, MAX_RETAINED_GENERATIONS, RUNTIME_SNAPSHOT_HASH_DOMAIN,
    RUNTIME_SNAPSHOT_SCHEMA,
};
