//! Implementation-status vocabulary for CLI commands.
//!
//! The vocabulary is the one the repository already uses in
//! `docs/engineering/05-feature-implementation-audit.md` §Status, extended with
//! the two states the CLI needs:
//!
//! | Status | Meaning |
//! |---|---|
//! | `MISSING` | no implementation symbol found anywhere in source |
//! | `DESIGNED_ONLY` | a schema or spec exists but no implementation |
//! | `PROTOTYPE` | implementation exists, zero test functions |
//! | `IMPLEMENTED_UNVERIFIED` | implementation and tests exist, no recorded run |
//! | `IMPLEMENTED_VERIFIED` | implementation, tests, and a recorded passing run |
//! | `BLOCKED` | implementation exists but a known gate prevents use |
//! | `STATIC_DEMO` | output is a fixed illustrative example, not measured |
//! | `NOT_IMPLEMENTED` | recognised command, no behaviour behind it |
//!
//! Every command's JSON carries one of these under `implementation_status`, and a
//! test asserts the value is drawn from this list. The point is that a caller —
//! or an auditor reading the JSON — can tell a measured answer from a fixture
//! without knowing which commands were finished.

use serde::{Deserialize, Serialize};

/// The vocabulary. `as_str` returns the exact token emitted in JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ImplementationStatus {
    Missing,
    DesignedOnly,
    Prototype,
    ImplementedUnverified,
    ImplementedVerified,
    Blocked,
    /// Output is a fixed illustrative example. The command may not be wrong, but
    /// it is not reporting anything it measured.
    StaticDemo,
    /// Recognised and routed, with no behaviour behind it.
    NotImplemented,
}

impl ImplementationStatus {
    /// The token as it appears in JSON. This is the authority for the emitted
    /// string; the serde rename is kept in agreement by
    /// `every_variant_serializes_to_its_token`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "MISSING",
            Self::DesignedOnly => "DESIGNED_ONLY",
            Self::Prototype => "PROTOTYPE",
            Self::ImplementedUnverified => "IMPLEMENTED_UNVERIFIED",
            Self::ImplementedVerified => "IMPLEMENTED_VERIFIED",
            Self::Blocked => "BLOCKED",
            Self::StaticDemo => "STATIC_DEMO",
            Self::NotImplemented => "NOT_IMPLEMENTED",
        }
    }

    /// Every variant, for exhaustive tests and for the reference doc's checker.
    pub const ALL: &'static [ImplementationStatus] = &[
        Self::Missing,
        Self::DesignedOnly,
        Self::Prototype,
        Self::ImplementedUnverified,
        Self::ImplementedVerified,
        Self::Blocked,
        Self::StaticDemo,
        Self::NotImplemented,
    ];

    /// True when the command produced something it actually measured, rather
    /// than an example or nothing.
    pub fn is_honest_report(self) -> bool {
        matches!(
            self,
            Self::ImplementedUnverified | Self::ImplementedVerified
        )
    }

    /// True when the command must exit `3` (not implemented / not found).
    pub fn implies_not_implemented(self) -> bool {
        matches!(self, Self::NotImplemented)
    }
}

/// Convenience alias for the implemented-but-not-run-against-a-real-dependency
/// state, which is the strongest claim any command in this CLI can honestly make
/// while the only recorded run is a local `cargo test`.
pub const IMPLEMENTED: ImplementationStatus = ImplementationStatus::ImplementedUnverified;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_variant_serializes_to_its_token() {
        for status in ImplementationStatus::ALL {
            let json = serde_json::to_string(status).unwrap();
            assert_eq!(
                json,
                format!("\"{}\"", status.as_str()),
                "serde rename disagrees with as_str for {status:?}"
            );
        }
    }

    #[test]
    fn the_vocabulary_is_exactly_the_documented_set() {
        assert_eq!(ImplementationStatus::ALL.len(), 8);
        assert!(ImplementationStatus::ALL.contains(&ImplementationStatus::NotImplemented));
        assert!(ImplementationStatus::ALL.contains(&ImplementationStatus::StaticDemo));
    }
}
