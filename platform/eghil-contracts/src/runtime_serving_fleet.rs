//! KF19 authoritative serving-fleet membership and legacy-bridge retirement.
//!
//! Membership is separate from KF18 per-process serving evidence.  A node can
//! admit traffic only when its stable inventory identity is enrolled for the
//! exact process incarnation and the fleet authority has not quarantined it.
//! Fleet membership events and the current projection must be committed
//! atomically by adapters.

use eghil_foundation::{futures::BoxFuture, AppError};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::runtime_activation::validate_authority_key;

pub const KF19_SERVING_PROTOCOL_VERSION: u32 = 19;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeFleetMemberStatus {
    Expected,
    Enrolled,
    Serving,
    Draining,
    Drained,
    Retired,
    Quarantined,
}

impl RuntimeFleetMemberStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Expected => "expected",
            Self::Enrolled => "enrolled",
            Self::Serving => "serving",
            Self::Draining => "draining",
            Self::Drained => "drained",
            Self::Retired => "retired",
            Self::Quarantined => "quarantined",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeFleetMemberRecord {
    pub authority_key: String,
    pub node_id: String,
    pub status: RuntimeFleetMemberStatus,
    pub membership_epoch: u64,
    pub node_incarnation_id: Option<Uuid>,
    pub protocol_version: u32,
    pub capabilities_sha256: Option<String>,
    pub failure_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeFleetMembershipTransition {
    pub authority_key: String,
    pub node_id: String,
    pub operation_id: Uuid,
    pub expected_membership_epoch: Option<u64>,
    pub next_status: RuntimeFleetMemberStatus,
    pub node_incarnation_id: Option<Uuid>,
    pub protocol_version: u32,
    pub capabilities_sha256: Option<String>,
    /// Bounded machine-readable code. Free-form exception data is forbidden.
    pub failure_code: Option<String>,
}

impl RuntimeFleetMembershipTransition {
    pub fn validate(&self) -> Result<(), AppError> {
        validate_authority_key(&self.authority_key)?;
        if self.node_id.is_empty()
            || self.node_id.len() > 128
            || !self.node_id.is_ascii()
            || self
                .node_id
                .bytes()
                .any(|b| b.is_ascii_control() || b == b' ')
        {
            return Err(AppError::validation(
                "KF19 fleet node id must be 1..128 printable non-space ASCII bytes",
            ));
        }
        if self.operation_id.is_nil() {
            return Err(AppError::validation(
                "KF19 fleet operation id must not be nil",
            ));
        }
        if self.protocol_version > i32::MAX as u32 {
            return Err(AppError::validation(
                "KF19 protocol version exceeds database INTEGER range",
            ));
        }
        if let Some(digest) = &self.capabilities_sha256 {
            validate_sha256("capabilities digest", digest)?;
        }
        if let Some(code) = &self.failure_code {
            if code.is_empty()
                || code.len() > 64
                || !code
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            {
                return Err(AppError::validation(
                    "KF19 failure code must match [a-z0-9_-]{1,64}",
                ));
            }
        }
        match self.next_status {
            RuntimeFleetMemberStatus::Expected => {
                if self.node_incarnation_id.is_some()
                    || self.protocol_version != 0
                    || self.capabilities_sha256.is_some()
                {
                    return Err(AppError::validation("expected fleet member must not carry a process incarnation or protocol evidence"));
                }
            }
            RuntimeFleetMemberStatus::Enrolled | RuntimeFleetMemberStatus::Serving => {
                if self
                    .node_incarnation_id
                    .map_or(true, |value| value.is_nil())
                    || self.protocol_version < KF19_SERVING_PROTOCOL_VERSION
                    || self.capabilities_sha256.is_none()
                {
                    return Err(AppError::validation("enrolled/serving fleet member requires a non-nil incarnation, KF19+ protocol and capabilities digest"));
                }
            }
            RuntimeFleetMemberStatus::Draining | RuntimeFleetMemberStatus::Drained => {
                if self
                    .node_incarnation_id
                    .map_or(true, |value| value.is_nil())
                {
                    return Err(AppError::validation(
                        "draining/drained fleet member requires a process incarnation",
                    ));
                }
            }
            RuntimeFleetMemberStatus::Retired => {
                if self.failure_code.is_some() {
                    return Err(AppError::validation(
                        "retired fleet member cannot carry a failure code",
                    ));
                }
            }
            RuntimeFleetMemberStatus::Quarantined => {
                if self.failure_code.is_none() {
                    return Err(AppError::validation(
                        "quarantined fleet member requires a bounded failure code",
                    ));
                }
            }
        }
        if self.next_status != RuntimeFleetMemberStatus::Quarantined && self.failure_code.is_some()
        {
            return Err(AppError::validation(
                "failure code is only valid for quarantined fleet members",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeServingFleetStatus {
    pub authority_key: String,
    pub membership_epoch: u64,
    pub member_count: u64,
    pub serving_count: u64,
    pub retired_count: u64,
    pub blocked_count: u64,
    pub inventory_sha256: String,
    pub inventory_complete: bool,
    pub legacy_bridge_sealed: bool,
}

impl RuntimeServingFleetStatus {
    pub fn validate(&self) -> Result<(), AppError> {
        validate_authority_key(&self.authority_key)?;
        if self.membership_epoch == 0 {
            return Err(AppError::persistence(
                "KF19 fleet membership epoch must be positive",
            ));
        }
        validate_sha256("fleet inventory digest", &self.inventory_sha256)?;
        if self
            .serving_count
            .saturating_add(self.retired_count)
            .saturating_add(self.blocked_count)
            != self.member_count
        {
            return Err(AppError::persistence(
                "KF19 fleet rollup counts do not sum to member count",
            ));
        }
        if self.legacy_bridge_sealed && self.member_count == 0 {
            return Err(AppError::persistence(
                "sealed KF19 fleet must have a non-empty inventory",
            ));
        }
        Ok(())
    }
}

/// DB-backed authority. `seal_legacy_bridge` is irreversible; the adapter must
/// lock the fleet head, recompute the inventory digest, ensure every member is
/// serving with a live KF18 lease or retired without one, and append the seal
/// event in the same transaction.
pub trait RuntimeServingFleetAuthority: Send + Sync {
    fn read_member<'a>(
        &'a self,
        authority_key: &'a str,
        node_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeFleetMemberRecord>, AppError>>;

    fn transition<'a>(
        &'a self,
        transition: RuntimeFleetMembershipTransition,
    ) -> BoxFuture<'a, Result<RuntimeFleetMemberRecord, AppError>>;

    fn read_status<'a>(
        &'a self,
        authority_key: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeServingFleetStatus>, AppError>>;

    fn seal_legacy_bridge<'a>(
        &'a self,
        authority_key: &'a str,
        expected_membership_epoch: u64,
        expected_inventory_sha256: &'a str,
    ) -> BoxFuture<'a, Result<RuntimeServingFleetStatus, AppError>>;

    /// Must require the exact stable member + process incarnation, protocol
    /// >= KF19, and `enrolled` or `serving` status. Called before each serving
    /// open and renewal; adapters repeat the check in lease acquire/renew SQL.
    fn assert_node_eligible<'a>(
        &'a self,
        authority_key: &'a str,
        node_id: &'a str,
        incarnation: Uuid,
    ) -> BoxFuture<'a, Result<(), AppError>>;
}

/// Canonical roster hash shared by deployment tooling and adapters. It binds
/// only stable node IDs: member status, process incarnation and membership
/// epochs legitimately change during drain/restart and must not invalidate the
/// inventory attestation. Input order is normalized and duplicate IDs rejected.
pub fn fleet_inventory_sha256(records: &[RuntimeFleetMemberRecord]) -> Result<String, AppError> {
    let mut rows = records.to_vec();
    rows.sort_by(|a, b| a.node_id.cmp(&b.node_id));
    let mut previous: Option<&str> = None;
    let mut preimage = Vec::with_capacity(rows.len() * 140 + 64);
    preimage.extend_from_slice(b"kelson-kf19-fleet-roster/v1\0");
    if let Some(first) = rows.first() {
        preimage.extend_from_slice(first.authority_key.as_bytes());
    }
    preimage.push(0);
    preimage.extend_from_slice(&(rows.len() as u64).to_be_bytes());
    for row in &rows {
        if previous == Some(row.node_id.as_str()) {
            return Err(AppError::validation(
                "KF19 fleet inventory contains duplicate node ids",
            ));
        }
        previous = Some(&row.node_id);
        if rows
            .first()
            .is_some_and(|first| first.authority_key != row.authority_key)
        {
            return Err(AppError::validation(
                "KF19 fleet inventory cannot mix authority keys",
            ));
        }
        preimage.extend_from_slice(&(row.node_id.len() as u64).to_be_bytes());
        preimage.extend_from_slice(row.node_id.as_bytes());
    }
    Ok(sha256_hex(&preimage))
}

pub fn validate_fleet_transition(
    current: Option<&RuntimeFleetMemberRecord>,
    next: &RuntimeFleetMembershipTransition,
) -> Result<(), AppError> {
    next.validate()?;
    let Some(current) = current else {
        if next.expected_membership_epoch.is_some()
            || next.next_status != RuntimeFleetMemberStatus::Expected
        {
            return Err(AppError::conflict(
                "first KF19 fleet membership event must be expected with no previous epoch",
            ));
        }
        return Ok(());
    };
    if current.authority_key != next.authority_key || current.node_id != next.node_id {
        return Err(AppError::conflict(
            "KF19 fleet membership stable identity cannot change",
        ));
    }
    if next.expected_membership_epoch != Some(current.membership_epoch) {
        return Err(AppError::conflict(
            "KF19 fleet membership compare-and-swap epoch mismatch",
        ));
    }
    if current.membership_epoch == u64::MAX {
        return Err(AppError::persistence(
            "KF19 fleet membership epoch exhausted",
        ));
    }
    let allowed = match current.status {
        RuntimeFleetMemberStatus::Expected => matches!(
            next.next_status,
            RuntimeFleetMemberStatus::Enrolled
                | RuntimeFleetMemberStatus::Retired
                | RuntimeFleetMemberStatus::Quarantined
        ),
        RuntimeFleetMemberStatus::Enrolled => matches!(
            next.next_status,
            RuntimeFleetMemberStatus::Serving
                | RuntimeFleetMemberStatus::Draining
                | RuntimeFleetMemberStatus::Retired
                | RuntimeFleetMemberStatus::Quarantined
        ),
        RuntimeFleetMemberStatus::Serving => matches!(
            next.next_status,
            RuntimeFleetMemberStatus::Draining | RuntimeFleetMemberStatus::Quarantined
        ),
        RuntimeFleetMemberStatus::Draining => matches!(
            next.next_status,
            RuntimeFleetMemberStatus::Drained | RuntimeFleetMemberStatus::Quarantined
        ),
        RuntimeFleetMemberStatus::Drained => matches!(
            next.next_status,
            RuntimeFleetMemberStatus::Enrolled
                | RuntimeFleetMemberStatus::Retired
                | RuntimeFleetMemberStatus::Quarantined
        ),
        RuntimeFleetMemberStatus::Quarantined => {
            next.next_status == RuntimeFleetMemberStatus::Retired
        }
        RuntimeFleetMemberStatus::Retired => false,
    };
    if !allowed {
        return Err(AppError::conflict(format!(
            "illegal KF19 fleet member transition {} -> {}",
            current.status.as_str(),
            next.next_status.as_str()
        )));
    }
    if matches!(
        next.next_status,
        RuntimeFleetMemberStatus::Enrolled
            | RuntimeFleetMemberStatus::Serving
            | RuntimeFleetMemberStatus::Draining
            | RuntimeFleetMemberStatus::Drained
            | RuntimeFleetMemberStatus::Quarantined
    ) && next.node_incarnation_id != current.node_incarnation_id
        // The incarnation may be (re)bound in exactly two places: when a
        // durably drained member is re-enrolled, and at *first* enrollment out
        // of `Expected`. An `Expected` record has no incarnation yet, so
        // without the second carve-out the enrollment transition is
        // unreachable: the guard below requires a non-nil incarnation on
        // `Enrolled`, and this guard forbids supplying one.
        && !(matches!(
            current.status,
            RuntimeFleetMemberStatus::Drained | RuntimeFleetMemberStatus::Expected
        ) && next.next_status == RuntimeFleetMemberStatus::Enrolled)
    {
        return Err(AppError::conflict(
            "KF19 process incarnation can change only when enrolling after a durable drained state",
        ));
    }
    if matches!(
        next.next_status,
        RuntimeFleetMemberStatus::Draining | RuntimeFleetMemberStatus::Drained
    ) && (next.protocol_version != current.protocol_version
        || next.capabilities_sha256 != current.capabilities_sha256)
    {
        return Err(AppError::conflict(
            "KF19 drain transitions must preserve the enrolled protocol and capability evidence",
        ));
    }
    if next.next_status == RuntimeFleetMemberStatus::Serving
        && current.status != RuntimeFleetMemberStatus::Enrolled
    {
        return Err(AppError::conflict(
            "KF19 serving transition requires prior enrollment",
        ));
    }
    Ok(())
}

fn validate_sha256(name: &str, value: &str) -> Result<(), AppError> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(AppError::validation(format!(
            "{name} must be 64 lowercase hexadecimal characters"
        )));
    }
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transition(
        status: RuntimeFleetMemberStatus,
        expected: Option<u64>,
        incarnation: Option<Uuid>,
    ) -> RuntimeFleetMembershipTransition {
        RuntimeFleetMembershipTransition {
            authority_key: "prod-eu".into(),
            node_id: "edge-01".into(),
            operation_id: Uuid::new_v4(),
            expected_membership_epoch: expected,
            next_status: status,
            node_incarnation_id: incarnation,
            protocol_version: if matches!(
                status,
                RuntimeFleetMemberStatus::Enrolled | RuntimeFleetMemberStatus::Serving
            ) {
                KF19_SERVING_PROTOCOL_VERSION
            } else {
                0
            },
            capabilities_sha256: if matches!(
                status,
                RuntimeFleetMemberStatus::Enrolled | RuntimeFleetMemberStatus::Serving
            ) {
                Some("a".repeat(64))
            } else {
                None
            },
            failure_code: if status == RuntimeFleetMemberStatus::Quarantined {
                Some("bad_attestation".into())
            } else {
                None
            },
        }
    }

    #[test]
    fn expected_enrolled_serving_drain_retire_sequence_is_monotonic() {
        let incarnation = Uuid::new_v4();
        let expected = transition(RuntimeFleetMemberStatus::Expected, None, None);
        assert!(validate_fleet_transition(None, &expected).is_ok());
        let expected_record = RuntimeFleetMemberRecord {
            authority_key: "prod-eu".into(),
            node_id: "edge-01".into(),
            status: RuntimeFleetMemberStatus::Expected,
            membership_epoch: 1,
            node_incarnation_id: None,
            protocol_version: 0,
            capabilities_sha256: None,
            failure_code: None,
        };
        let enrolled = transition(
            RuntimeFleetMemberStatus::Enrolled,
            Some(1),
            Some(incarnation),
        );
        assert!(validate_fleet_transition(Some(&expected_record), &enrolled).is_ok());
        let serving_record = RuntimeFleetMemberRecord {
            authority_key: "prod-eu".into(),
            node_id: "edge-01".into(),
            status: RuntimeFleetMemberStatus::Enrolled,
            membership_epoch: 2,
            node_incarnation_id: Some(incarnation),
            protocol_version: 19,
            capabilities_sha256: Some("a".repeat(64)),
            failure_code: None,
        };
        assert!(validate_fleet_transition(
            Some(&serving_record),
            &transition(
                RuntimeFleetMemberStatus::Serving,
                Some(2),
                Some(incarnation)
            )
        )
        .is_ok());
        assert!(validate_fleet_transition(
            Some(&serving_record),
            &transition(RuntimeFleetMemberStatus::Retired, Some(1), None)
        )
        .is_err());
    }

    #[test]
    fn process_incarnation_cannot_change_until_old_incarnation_is_drained() {
        let old = Uuid::new_v4();
        let new = Uuid::new_v4();
        let serving = RuntimeFleetMemberRecord {
            authority_key: "prod-eu".into(),
            node_id: "edge-01".into(),
            status: RuntimeFleetMemberStatus::Serving,
            membership_epoch: 5,
            node_incarnation_id: Some(old),
            protocol_version: 19,
            capabilities_sha256: Some("a".repeat(64)),
            failure_code: None,
        };
        assert!(validate_fleet_transition(
            Some(&serving),
            &transition(RuntimeFleetMemberStatus::Enrolled, Some(5), Some(new))
        )
        .is_err());
        let drained = RuntimeFleetMemberRecord {
            status: RuntimeFleetMemberStatus::Drained,
            membership_epoch: 6,
            ..serving
        };
        assert!(validate_fleet_transition(
            Some(&drained),
            &transition(RuntimeFleetMemberStatus::Enrolled, Some(6), Some(new))
        )
        .is_ok());
    }

    #[test]
    fn retired_is_terminal_and_inventory_is_order_independent() {
        let one = RuntimeFleetMemberRecord {
            authority_key: "prod-eu".into(),
            node_id: "edge-01".into(),
            status: RuntimeFleetMemberStatus::Retired,
            membership_epoch: 3,
            node_incarnation_id: None,
            protocol_version: 0,
            capabilities_sha256: None,
            failure_code: None,
        };
        let mut two = one.clone();
        two.node_id = "edge-02".into();
        assert_eq!(
            fleet_inventory_sha256(&[one.clone(), two.clone()]).unwrap(),
            fleet_inventory_sha256(&[two.clone(), one.clone()]).unwrap()
        );
        assert!(validate_fleet_transition(
            Some(&one),
            &transition(
                RuntimeFleetMemberStatus::Enrolled,
                Some(3),
                Some(Uuid::new_v4())
            )
        )
        .is_err());
        assert!(fleet_inventory_sha256(&[one.clone(), one]).is_err());
    }

    #[test]
    fn quarantine_requires_a_reason_and_can_only_resolve_to_retired() {
        let incarnation = Uuid::new_v4();
        let enrolled = RuntimeFleetMemberRecord {
            authority_key: "prod-eu".into(),
            node_id: "edge-01".into(),
            status: RuntimeFleetMemberStatus::Enrolled,
            membership_epoch: 4,
            node_incarnation_id: Some(incarnation),
            protocol_version: KF19_SERVING_PROTOCOL_VERSION,
            capabilities_sha256: Some("a".repeat(64)),
            failure_code: None,
        };
        let quarantine = transition(
            RuntimeFleetMemberStatus::Quarantined,
            Some(4),
            Some(incarnation),
        );
        assert!(validate_fleet_transition(Some(&enrolled), &quarantine).is_ok());
        let quarantined = RuntimeFleetMemberRecord {
            status: RuntimeFleetMemberStatus::Quarantined,
            membership_epoch: 5,
            failure_code: Some("bad_attestation".into()),
            ..enrolled
        };
        assert!(validate_fleet_transition(
            Some(&quarantined),
            &transition(RuntimeFleetMemberStatus::Retired, Some(5), None)
        )
        .is_ok());
        assert!(validate_fleet_transition(
            Some(&quarantined),
            &transition(
                RuntimeFleetMemberStatus::Enrolled,
                Some(5),
                Some(incarnation)
            )
        )
        .is_err());
    }

    #[test]
    fn stale_epochs_and_mixed_authority_inventory_are_rejected() {
        let one = RuntimeFleetMemberRecord {
            authority_key: "prod-eu".into(),
            node_id: "edge-01".into(),
            status: RuntimeFleetMemberStatus::Retired,
            membership_epoch: 3,
            node_incarnation_id: None,
            protocol_version: 0,
            capabilities_sha256: None,
            failure_code: None,
        };
        let stale = transition(
            RuntimeFleetMemberStatus::Enrolled,
            Some(2),
            Some(Uuid::new_v4()),
        );
        assert!(validate_fleet_transition(Some(&one), &stale).is_err());
        let mut other = one.clone();
        other.node_id = "edge-02".into();
        other.authority_key = "prod-us".into();
        assert!(fleet_inventory_sha256(&[one, other]).is_err());
    }
}
