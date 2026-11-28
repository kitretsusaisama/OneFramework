//! Shared KF10 lifecycle hashing and state normalization.
//!
//! The two SQL drivers call these exact helpers so their request receipts and
//! immutable event-chain digests are byte-identical for equivalent commands.

use platform_services::tenancy::TenantLifecycleState;
use serde::Serialize;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Serialize)]
struct LifecycleEventMaterial<'a> {
    tenant_id: Uuid,
    revision: u64,
    operation_key: &'a str,
    actor_principal_id: Uuid,
    action: &'a str,
    from_state: Option<&'a str>,
    to_state: &'a str,
    reason: &'a str,
    previous_hash: Option<&'a [u8]>,
}

#[derive(Serialize)]
struct LifecycleApprovedEventMaterial<'a> {
    tenant_id: Uuid,
    revision: u64,
    operation_key: &'a str,
    actor_principal_id: Uuid,
    approver_principal_id: Uuid,
    action: &'a str,
    from_state: Option<&'a str>,
    to_state: &'a str,
    reason: &'a str,
    previous_hash: Option<&'a [u8]>,
}

pub fn payload_hash<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(value)
        .map_err(|error| format!("serialize lifecycle request: {error}"))?;
    Ok(Sha256::digest(bytes).to_vec())
}

#[allow(clippy::too_many_arguments)]
pub fn event_hash(
    tenant_id: Uuid,
    revision: u64,
    operation_key: &str,
    actor_principal_id: Uuid,
    action: &str,
    from_state: Option<&str>,
    to_state: &str,
    reason: &str,
    previous_hash: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let material = LifecycleEventMaterial {
        tenant_id,
        revision,
        operation_key,
        actor_principal_id,
        action,
        from_state,
        to_state,
        reason,
        previous_hash,
    };
    payload_hash(&material)
}

#[allow(clippy::too_many_arguments)]
pub fn event_hash_with_approver(
    tenant_id: Uuid,
    revision: u64,
    operation_key: &str,
    actor_principal_id: Uuid,
    approver_principal_id: Uuid,
    action: &str,
    from_state: Option<&str>,
    to_state: &str,
    reason: &str,
    previous_hash: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let material = LifecycleApprovedEventMaterial {
        tenant_id,
        revision,
        operation_key,
        actor_principal_id,
        approver_principal_id,
        action,
        from_state,
        to_state,
        reason,
        previous_hash,
    };
    payload_hash(&material)
}

/// State timestamps are assigned from the database clock returned inside the
/// write transaction. This avoids trusting application clocks for lifecycle
/// audit ordering and lease-sensitive state transitions.
pub fn apply_database_time(
    state: TenantLifecycleState,
    now: OffsetDateTime,
) -> TenantLifecycleState {
    match state {
        TenantLifecycleState::Suspended { reason, .. } => {
            TenantLifecycleState::Suspended { reason, at: now }
        }
        TenantLifecycleState::Quarantined { reason, .. } => {
            TenantLifecycleState::Quarantined { reason, at: now }
        }
        TenantLifecycleState::Migrating { target_region, .. } => TenantLifecycleState::Migrating {
            target_region,
            started_at: now,
        },
        TenantLifecycleState::Exporting { target, .. } => TenantLifecycleState::Exporting {
            target,
            started_at: now,
        },
        TenantLifecycleState::Deleting { .. } => {
            TenantLifecycleState::Deleting { requested_at: now }
        }
        TenantLifecycleState::Deleted { .. } => TenantLifecycleState::Deleted { at: now },
        TenantLifecycleState::Restoring { .. } => {
            TenantLifecycleState::Restoring { started_at: now }
        }
        TenantLifecycleState::Terminated { .. } => TenantLifecycleState::Terminated { at: now },
        other => other,
    }
}
