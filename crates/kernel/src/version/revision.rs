//! Monotonic revision identifiers for configuration, authorization, and features.

use serde::{Deserialize, Serialize};

macro_rules! typed_revision {
    ($name:ident, $doc:expr) => {
        #[doc = $doc]
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub u64);

        impl $name {
            pub const fn new(rev: u64) -> Self {
                Self(rev)
            }

            pub const fn value(&self) -> u64 {
                self.0
            }

            pub fn next(&self) -> Self {
                Self(self.0 + 1)
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "r{}", self.0)
            }
        }
    };
}

typed_revision!(
    AuthorizationRevision,
    "Revision of principal authorization facts."
);
typed_revision!(FeatureRevision, "Revision of tenant feature-flag bindings.");
typed_revision!(
    ConfigRevision,
    "Revision of tenant configuration overrides."
);
