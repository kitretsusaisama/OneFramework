//! Typed identifiers (TCB). Every id is a namespaced newtype; raw Uuids do not
//! cross module boundaries. UUID v7 keeps ids time-ordered for btree indexes.

pub use kernel::identity::{
    ActorId, CorrelationId, ExecutionId, OperationId, PrincipalId, TenantId,
};

macro_rules! typed_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub uuid::Uuid);

        impl $name {
            pub fn new() -> Self {
                Self(uuid::Uuid::now_v7())
            }
            pub fn from_uuid(u: uuid::Uuid) -> Self {
                Self(u)
            }
            pub fn as_uuid(&self) -> &uuid::Uuid {
                &self.0
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

typed_id!(
    /// Transport-level identifier (HTTP request, CLI invocation...).
    RequestId
);
typed_id!(
    /// Principal <tenant/organization membership edge.
    MembershipId
);
typed_id!(
    /// Node in the scope graph (LE/BU/Region/Location/Dept/CostCenter/Warehouse/custom).
    ScopeNodeId
);
typed_id!(
    /// Delta stream identifier.
    StreamId
);
typed_id!(
    /// DeltaStone identifier.
    DeltaId
);
typed_id!(
    /// Audit record identifier.
    AuditId
);
typed_id!(
    /// Outbox message identifier.
    OutboxId
);
typed_id!(
    /// Elevation lease identifier (P4/P5).
    LeaseId
);
typed_id!(
    /// Observability trace: joins logs/spans of one execution across services (S1).
    TraceId
);

typed_id!(
    /// Telemetry event identifier (Sentinel S5).
    EventId
);
typed_id!(
    /// Span identifier within a trace (Sentinel S5).
    SpanId
);
typed_id!(
    /// Incident identifier for incident mode (Sentinel S5, D-76).
    IncidentId
);

/// Opaque 128-bit random token (hex) for cache locks / one-shot secrets.
/// Not a typed id: deliberately unguessable, never parsed or ordered.
pub fn lock_token() -> String {
    uuid::Uuid::now_v7().as_hyphenated().to_string()
}

/// Random (v4) UUID generation (Wave 8, docs/19 "Helpers"; Laravel
/// `Str::uuid` counterpart). Typed ids stay v7-ordered — this is the plain
/// random generator for callers that want a value, not an identity.
pub fn uuid() -> uuid::Uuid {
    uuid::Uuid::new_v4()
}

/// ULID generation (Wave 8, docs/19 "Helpers"; Laravel `Str::ulid`
/// counterpart): 26-char Crockford base32 = 48-bit millisecond timestamp +
/// 80 random bits — exactly the shape the `ulid` validation rule and route
/// constraint accept (`[0-9A-HJKMNP-TV-Z]{26}`, uppercase, no I/L/O/U).
pub fn ulid() -> String {
    use rand::Rng;
    const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let now_ms = time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000;
    let ms = now_ms.clamp(0, i128::from(u64::MAX >> 16)) as u64; // 48-bit field
    let stamp = (ms << 2) as u128; // 48 -> 50 bits: ten 5-bit chars
    let mut rng = rand::thread_rng();
    let mut random_bits: u128 = 0;
    for _ in 0..10 {
        random_bits = (random_bits << 8) | u128::from(rng.gen::<u8>());
    } // exactly 80 bits: sixteen 5-bit chars
    let mut out = String::with_capacity(26);
    for index in 0..10usize {
        out.push(CROCKFORD[((stamp >> (5 * (9 - index))) & 31) as usize] as char);
    }
    for index in 0..16usize {
        out.push(CROCKFORD[((random_bits >> (5 * (15 - index))) & 31) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_helper_generates_random_v4_values() {
        let first = uuid();
        let second = uuid();
        assert_ne!(first, second);
        assert_eq!(first.get_version(), Some(uuid::Version::Random));
        // Round-trips through the string form callers will serialize.
        let parsed = uuid::Uuid::parse_str(&first.to_string()).expect("hyphenated form");
        assert_eq!(parsed, first);
    }

    #[test]
    fn ulid_helper_is_26_crockford_chars() {
        const CROCKFORD: &str = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
        let first = ulid();
        assert_eq!(first.len(), 26, "{first}");
        assert!(first.chars().all(|c| CROCKFORD.contains(c)), "{first}");
        // 80 random bits make a repeat astronomically unlikely.
        assert_ne!(first, ulid());
    }

    #[test]
    fn ulid_timestamp_decodes_into_the_now_window() {
        const CROCKFORD: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
        let before_ms = time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000;
        let id = ulid();
        let mut stamp: u128 = 0;
        for byte in &id.as_bytes()[..10] {
            let digit = CROCKFORD
                .iter()
                .position(|b| b == byte)
                .expect("crockford digit");
            stamp = (stamp << 5) | u128::try_from(digit).expect("fits 5 bits");
        }
        let decoded_ms = i128::from(u64::try_from(stamp >> 2).expect("48-bit field"));
        let after_ms = time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000;
        assert!(
            decoded_ms >= before_ms && decoded_ms <= after_ms,
            "decoded {decoded_ms} outside window [{before_ms}, {after_ms}]"
        );
    }
}
