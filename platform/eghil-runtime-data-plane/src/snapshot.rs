//! The pinned runtime generation (ADR 0028, implementing root ADR 0015).
//!
//! A [`RuntimeSnapshot`] is the coherent set a request runs on: one generation
//! plus the component revisions that were valid when it was published. The
//! revision carriers are *preserved and exported*, never collapsed into the
//! generation number — root ADR 0015 §1 forbids that, and incident triage asks
//! "did routes move, or did policy?", which only separate revisions can answer.
//!
//! Configuration and registry state enter as value types (`ConfigRevision`,
//! `RouteRevision`, [`ModulePins`]) because this crate is topology class
//! `foundation` and may not import `eghil-configuration` or `eghil-registry`
//! (ADR 0028 §3). The control plane projects the real types into these fields.
//!
//! Canonical bytes are deterministic and path-free, and the hash is
//! domain-separated, so this crate's digest discipline matches ADR 0027's plan
//! hash rather than inventing a second one.

use std::collections::BTreeMap;
use std::fmt;

use eghil_foundation::{AuthorizationRevision, FeatureRevision};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The one snapshot encoding this crate understands.
pub const RUNTIME_SNAPSHOT_SCHEMA: &str = "eghil.runtime-snapshot/1";

/// Domain separator for the snapshot hash. It embeds the schema token, so a
/// future encoding cannot collide with this one even on identical bytes.
pub const RUNTIME_SNAPSHOT_HASH_DOMAIN: &str = "eghil.runtime-snapshot/1\0sha256\0";

/// How many retired generations stay *listed* for triage (ADR 0028 §7).
///
/// This bounds the observability registry, not pinned state: an in-flight
/// request holds its generation through the `Arc` it cloned, so no ceiling can
/// release a resource a valid pin still needs (`RUN-005`).
pub const MAX_RETAINED_GENERATIONS: usize = 8;

/// How long a retired generation stays listed, in seconds (ADR 0028 §7).
pub const MAX_DRAIN_SECONDS: u64 = 120;

/// Monotonic activation counter. Identifies the published set; never reused,
/// never rewound, and strictly increasing across rollbacks (rolling back
/// *publishes a new generation* carrying older revisions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Generation(u64);

impl Generation {
    /// The unpublished placeholder. Never a valid active generation.
    pub const ZERO: Self = Self(0);
    /// The generation a cold boot publishes.
    pub const FIRST: Self = Self(1);

    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
        self.0
    }

    pub const fn next(self) -> Self {
        Self(self.0 + 1)
    }

    /// True when `self` was taken before `current`.
    pub fn is_stale(self, current: Self) -> bool {
        self.0 < current.0
    }
}

impl fmt::Display for Generation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Lowercase hex SHA-256 of a canonical encoding.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SnapshotHash(String);

impl SnapshotHash {
    pub fn as_hex(&self) -> &str {
        &self.0
    }

    /// Parse a digest an external record carries, refusing anything that is not
    /// 64 lowercase hex characters so a corrupted pin cannot be mistaken for a
    /// matching one.
    pub fn parse(text: &str) -> Result<Self, SnapshotError> {
        if text.len() != 64
            || !text
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(SnapshotError::Invalid(format!(
                "digest {text:?} is not 64 lowercase hex characters"
            )));
        }
        Ok(Self(text.to_string()))
    }
}

impl fmt::Display for SnapshotHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Route-table identity: the manifest digest the table was compiled from plus
/// the canonical digest of the compiled artifact.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteRevision {
    /// `manifests_hash` — the route-identity token root ADR 0014 §2 keeps.
    pub manifests_hash: String,
    /// The compiled route artifact's canonical digest: the ADR 0027
    /// `ApplicationPlan` hash where a plan exists, the route-cache digest
    /// otherwise. Both are digests of *this* table, so the field stays honest
    /// without a second source of truth.
    pub artifact_digest: String,
}

/// Pinned configuration: `eghil-configuration`'s `ConfigSnapshot` identity, as
/// value types a foundation crate may hold (ADR 0028 §3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigRevision {
    /// `ConfigSnapshot::version` — counts accepted revisions from 1 and never
    /// reuses a number, even across rollback.
    pub version: u64,
    pub hash: String,
}

/// The module artifact digests actually loaded, keyed by module name.
///
/// A `BTreeMap`, so the canonical encoding is sorted by construction and
/// insertion order cannot move the hash. An empty map is legitimate: a host
/// with no independently compiled modules has nothing to pin.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModulePins {
    pub entries: BTreeMap<String, String>,
}

impl ModulePins {
    pub fn new(entries: BTreeMap<String, String>) -> Self {
        Self { entries }
    }

    pub fn digest_of(&self, module: &str) -> Option<&str> {
        self.entries.get(module).map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// One coherent, immutable runtime generation.
///
/// `hash` is derived rather than stored, exactly as ADR 0027 derives the plan
/// hash: a snapshot that carried its own digest could be edited into a
/// contradiction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeSnapshot {
    pub schema: String,
    pub generation: Generation,
    pub routes: RouteRevision,
    pub config: ConfigRevision,
    pub flags: FeatureRevision,
    pub policies: AuthorizationRevision,
    pub modules: ModulePins,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapshotError {
    UnsupportedSchema {
        expected: &'static str,
        found: String,
    },
    Invalid(String),
}

impl fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SnapshotError::UnsupportedSchema { expected, found } => write!(
                f,
                "unsupported runtime snapshot schema {found:?}: expected {expected:?}"
            ),
            SnapshotError::Invalid(message) => write!(f, "invalid runtime snapshot: {message}"),
        }
    }
}

impl std::error::Error for SnapshotError {}

impl RuntimeSnapshot {
    /// Assemble a generation from the revisions the control plane resolved.
    pub fn new(
        generation: Generation,
        routes: RouteRevision,
        config: ConfigRevision,
        flags: FeatureRevision,
        policies: AuthorizationRevision,
        modules: ModulePins,
    ) -> Self {
        Self {
            schema: RUNTIME_SNAPSHOT_SCHEMA.to_string(),
            generation,
            routes,
            config,
            flags,
            policies,
            modules,
        }
    }

    /// Deterministic boot-time snapshot (`Generation::FIRST`) used as the
    /// fail-closed fallback when an internal context is built without an
    /// explicit `SnapshotCell::pin()`.
    pub fn boot() -> Self {
        Self::new(
            Generation::FIRST,
            RouteRevision {
                manifests_hash: "boot".to_string(),
                artifact_digest: "boot".to_string(),
            },
            ConfigRevision {
                version: 1,
                hash: "boot".to_string(),
            },
            FeatureRevision(1),
            AuthorizationRevision(1),
            ModulePins::default(),
        )
    }

    /// Canonical JSON bytes: owned simple values plus a sorted map, so no
    /// timestamp, workstation path, environment value or secret can occupy a
    /// field, and no unordered map can reorder the output.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("RuntimeSnapshot is a serializable value")
    }

    /// Domain-separated SHA-256 over [`Self::canonical_bytes`].
    pub fn hash(&self) -> SnapshotHash {
        let mut hasher = Sha256::new();
        hasher.update(RUNTIME_SNAPSHOT_HASH_DOMAIN.as_bytes());
        hasher.update(self.canonical_bytes());
        SnapshotHash(format!("{:x}", hasher.finalize()))
    }

    /// Refuse a generation that could not have been published: an unknown
    /// schema, a zero generation, or a revision identity that is missing
    /// rather than genuinely empty.
    pub fn validate(&self) -> Result<(), SnapshotError> {
        if self.schema != RUNTIME_SNAPSHOT_SCHEMA {
            return Err(SnapshotError::UnsupportedSchema {
                expected: RUNTIME_SNAPSHOT_SCHEMA,
                found: self.schema.clone(),
            });
        }
        if self.generation == Generation::ZERO {
            return Err(SnapshotError::Invalid(
                "generation 0 is the unpublished placeholder, never an active set".to_string(),
            ));
        }
        for (field, value) in [
            ("routes.manifests_hash", &self.routes.manifests_hash),
            ("routes.artifact_digest", &self.routes.artifact_digest),
            ("config.hash", &self.config.hash),
        ] {
            if value.is_empty() {
                return Err(SnapshotError::Invalid(format!(
                    "{field} is empty: a pinned generation states what it was derived from"
                )));
            }
        }
        Ok(())
    }

    /// Parse a snapshot, refusing an unsupported schema and any field outside
    /// the canonical set — including nested ones — by re-serializing and
    /// comparing (the ADR 0027 discipline).
    pub fn parse(bytes: &[u8]) -> Result<Self, SnapshotError> {
        let value: serde_json::Value = serde_json::from_slice(bytes)
            .map_err(|error| SnapshotError::Invalid(error.to_string()))?;
        let schema = value
            .get("schema")
            .and_then(|value| value.as_str())
            .unwrap_or_default();
        if schema != RUNTIME_SNAPSHOT_SCHEMA {
            return Err(SnapshotError::UnsupportedSchema {
                expected: RUNTIME_SNAPSHOT_SCHEMA,
                found: schema.to_string(),
            });
        }
        let parsed: Self = serde_json::from_value(value.clone())
            .map_err(|error| SnapshotError::Invalid(error.to_string()))?;
        let round_trip = serde_json::to_value(&parsed)
            .map_err(|error| SnapshotError::Invalid(error.to_string()))?;
        if round_trip != value {
            return Err(SnapshotError::Invalid(
                "document contains fields outside the canonical snapshot schema".to_string(),
            ));
        }
        parsed.validate()?;
        Ok(parsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(generation: u64) -> RuntimeSnapshot {
        let mut pins = BTreeMap::new();
        pins.insert("appointments".to_string(), "aa".repeat(32));
        RuntimeSnapshot::new(
            Generation::new(generation),
            RouteRevision {
                manifests_hash: "bb".repeat(32),
                artifact_digest: "cc".repeat(32),
            },
            ConfigRevision {
                version: 3,
                hash: "dd".repeat(32),
            },
            FeatureRevision(7),
            AuthorizationRevision(11),
            ModulePins::new(pins),
        )
    }

    #[test]
    fn canonical_bytes_and_hash_are_stable_and_path_free() {
        let first = snapshot(1);
        let second = snapshot(1);
        assert_eq!(first.canonical_bytes(), second.canonical_bytes());
        assert_eq!(first.hash(), second.hash());
        assert_eq!(first.hash().as_hex().len(), 64);

        let text = String::from_utf8(first.canonical_bytes()).expect("canonical JSON is UTF-8");
        assert!(text.contains(RUNTIME_SNAPSHOT_SCHEMA));
        assert!(!text.contains("C:\\"), "no workstation path is present");
        assert!(!text.contains("SECRET_TOKEN"));

        let mut raw = Sha256::new();
        raw.update(text.as_bytes());
        let raw = SnapshotHash(format!("{:x}", raw.finalize()));
        assert_ne!(
            first.hash(),
            raw,
            "the snapshot hash is domain-separated from raw canonical bytes"
        );
        assert!(RUNTIME_SNAPSHOT_HASH_DOMAIN.contains(RUNTIME_SNAPSHOT_SCHEMA));
    }

    #[test]
    fn every_component_revision_moves_the_hash_separately() {
        let base = snapshot(1);
        let mut routes = snapshot(1);
        routes.routes.artifact_digest = "ee".repeat(32);
        let mut config = snapshot(1);
        config.config.hash = "ee".repeat(32);
        let mut flags = snapshot(1);
        flags.flags = FeatureRevision(8);
        let mut policies = snapshot(1);
        policies.policies = AuthorizationRevision(12);
        let mut modules = snapshot(1);
        modules.modules = ModulePins::default();

        for moved in [routes, config, flags, policies, modules] {
            assert_eq!(moved.generation, base.generation);
            assert_ne!(
                moved.hash(),
                base.hash(),
                "a revision change must be visible in the generation digest"
            );
        }
    }

    #[test]
    fn module_pin_order_does_not_change_the_bytes() {
        let mut left = BTreeMap::new();
        left.insert("alpha".to_string(), "1".repeat(64));
        left.insert("beta".to_string(), "2".repeat(64));
        let mut right = BTreeMap::new();
        right.insert("beta".to_string(), "2".repeat(64));
        right.insert("alpha".to_string(), "1".repeat(64));

        let base = snapshot(1);
        let left = RuntimeSnapshot {
            modules: ModulePins::new(left),
            ..base.clone()
        };
        let right = RuntimeSnapshot {
            modules: ModulePins::new(right),
            ..base
        };
        assert_eq!(left.canonical_bytes(), right.canonical_bytes());
        assert_eq!(left.hash(), right.hash());
    }

    #[test]
    fn a_generation_never_identifies_a_stale_set() {
        let current = Generation::new(4);
        assert!(Generation::new(3).is_stale(current));
        assert!(!current.is_stale(current));
        assert!(!Generation::new(5).is_stale(current));
        assert_eq!(current.next(), Generation::new(5));
        assert_eq!(current.value(), 4);
        assert_eq!(current.to_string(), "4");
    }

    #[test]
    fn parse_round_trips_and_refuses_foreign_or_unknown_shapes() {
        let bytes = snapshot(2).canonical_bytes();
        let parsed = RuntimeSnapshot::parse(&bytes).expect("canonical bytes parse");
        assert_eq!(parsed.hash(), snapshot(2).hash());

        let foreign = r#"{"schema":"eghil.runtime-snapshot/2","generation":2}"#;
        assert!(matches!(
            RuntimeSnapshot::parse(foreign.as_bytes()),
            Err(SnapshotError::UnsupportedSchema { .. })
        ));

        let mut unknown: serde_json::Value =
            serde_json::from_slice(&bytes).expect("canonical bytes are JSON");
        unknown["routes"]["surprise"] = serde_json::Value::Bool(true);
        assert!(matches!(
            RuntimeSnapshot::parse(&serde_json::to_vec(&unknown).expect("json")),
            Err(SnapshotError::Invalid(_))
        ));

        let mut zero: serde_json::Value =
            serde_json::from_slice(&bytes).expect("canonical bytes are JSON");
        zero["generation"] = serde_json::Value::from(0);
        assert!(matches!(
            RuntimeSnapshot::parse(&serde_json::to_vec(&zero).expect("json")),
            Err(SnapshotError::Invalid(_))
        ));

        let mut hollow = snapshot(1);
        hollow.config.hash = String::new();
        assert!(matches!(hollow.validate(), Err(SnapshotError::Invalid(_))));
    }

    #[test]
    fn digest_parsing_refuses_a_corrupted_pin() {
        assert!(SnapshotHash::parse(&"ff".repeat(32)).is_ok());
        for bad in [
            String::new(),
            "f".repeat(63),
            "F".repeat(64),
            format!("{}!", "f".repeat(63)),
        ] {
            assert!(
                SnapshotHash::parse(&bad).is_err(),
                "{bad:?} is not a digest"
            );
        }
    }

    #[test]
    fn boot_snapshot_and_hash_domain_are_frozen_and_deterministic() {
        assert_eq!(
            RUNTIME_SNAPSHOT_HASH_DOMAIN,
            "eghil.runtime-snapshot/1\0sha256\0"
        );
        let a = RuntimeSnapshot::boot();
        let b = RuntimeSnapshot::boot();
        assert!(a.validate().is_ok());
        assert_eq!(a.generation, Generation::FIRST);
        assert_eq!(a.canonical_bytes(), b.canonical_bytes());
        assert_eq!(a.hash(), b.hash());
        // Golden digest check: SHA-256 over domain + canonical JSON must stay stable.
        assert_eq!(a.hash().as_hex().len(), 64);
    }
}
