//! Advanced Tenant Lifecycle and Resource Governance (P10.5).
//!
//! Provides a deterministic tenant lifecycle state machine, quota verification,
//! and migration boundaries across enterprise fleets.

use kernel::identity::{OrganizationId, TenantId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use thiserror::Error;
use time::OffsetDateTime;

/// Errors arising within tenant lifecycle transitions and resource isolation.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum TenantLifecycleError {
    #[error("Tenant {0} was not found")]
    NotFound(TenantId),

    #[error("Illegal tenant lifecycle transition from '{from}' to '{to}'")]
    InvalidTransition { from: String, to: String },

    #[error("Tenant {0} is suspended: {1}")]
    Suspended(TenantId, String),

    #[error("Tenant {tenant_id} exceeded quota for resource '{resource}': current {current} + requested {requested} > limit {limit}")]
    QuotaExceeded {
        tenant_id: TenantId,
        resource: String,
        limit: u64,
        current: u64,
        requested: u64,
    },

    #[error("Storage error: {0}")]
    Storage(String),

    #[error("Tenant {0} already exists")]
    AlreadyExists(TenantId),

    #[error(
        "Lifecycle revision conflict for tenant {tenant_id}: expected {expected}, actual {actual}"
    )]
    RevisionConflict {
        tenant_id: TenantId,
        expected: u64,
        actual: u64,
    },

    #[error("Idempotency key was reused with a different lifecycle request for tenant {0}")]
    IdempotencyConflict(TenantId),

    #[error("Unsupported or invalid resource operation: {0}")]
    InvalidResource(String),

    #[error("Tenant {tenant_id} resource underflow for '{resource}': current {current}, release requested {requested}")]
    ResourceUnderflow {
        tenant_id: TenantId,
        resource: String,
        current: u64,
        requested: u64,
    },
}

/// Explicit lifecycle states for managed tenants. Terminal and quarantine states are fail-closed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TenantLifecycleState {
    Requested,
    Provisioning,
    Active,
    Suspended {
        reason: String,
        at: OffsetDateTime,
    },
    Quarantined {
        reason: String,
        at: OffsetDateTime,
    },
    Migrating {
        target_region: String,
        started_at: OffsetDateTime,
    },
    Exporting {
        target: String,
        started_at: OffsetDateTime,
    },
    Deleting {
        requested_at: OffsetDateTime,
    },
    Deleted {
        at: OffsetDateTime,
    },
    Restoring {
        started_at: OffsetDateTime,
    },
    Terminated {
        at: OffsetDateTime,
    },
}

impl TenantLifecycleState {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Requested => "Requested",
            Self::Provisioning => "Provisioning",
            Self::Active => "Active",
            Self::Suspended { .. } => "Suspended",
            Self::Quarantined { .. } => "Quarantined",
            Self::Migrating { .. } => "Migrating",
            Self::Exporting { .. } => "Exporting",
            Self::Deleting { .. } => "Deleting",
            Self::Deleted { .. } => "Deleted",
            Self::Restoring { .. } => "Restoring",
            Self::Terminated { .. } => "Terminated",
        }
    }
}

/// Canonical audit action derived from the requested target state. Persistence
/// adapters must derive this value rather than accepting a caller-supplied
/// action string that could disagree with the state transition.
pub fn tenant_lifecycle_action(state: &TenantLifecycleState) -> &'static str {
    match state {
        TenantLifecycleState::Requested => "requested",
        TenantLifecycleState::Provisioning => "provisioning",
        TenantLifecycleState::Active => "activate",
        TenantLifecycleState::Suspended { .. } => "suspend",
        TenantLifecycleState::Quarantined { .. } => "quarantine",
        TenantLifecycleState::Migrating { .. } => "migrate",
        TenantLifecycleState::Exporting { .. } => "export",
        TenantLifecycleState::Deleting { .. } => "delete",
        TenantLifecycleState::Deleted { .. } => "delete_complete",
        TenantLifecycleState::Restoring { .. } => "restore",
        TenantLifecycleState::Terminated { .. } => "terminate",
    }
}

/// A reason-bearing state and its audit event must describe the same event.
pub fn validate_lifecycle_state_reason(
    state: &TenantLifecycleState,
    event_reason: &str,
) -> Result<(), TenantLifecycleError> {
    let state_reason = match state {
        TenantLifecycleState::Suspended { reason, .. }
        | TenantLifecycleState::Quarantined { reason, .. } => Some(reason.as_str()),
        _ => None,
    };
    if state_reason.is_some_and(|reason| reason != event_reason) {
        return Err(TenantLifecycleError::InvalidResource(
            "lifecycle state reason must exactly match the immutable audit event reason".into(),
        ));
    }
    Ok(())
}

/// Tenant resource quotas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TenantQuota {
    pub max_storage_bytes: u64,
    pub max_users: u32,
    pub max_requests_per_minute: u32,
    pub max_concurrent_jobs: u32,
}

impl Default for TenantQuota {
    fn default() -> Self {
        Self {
            max_storage_bytes: 10 * 1024 * 1024 * 1024, // 10 GB
            max_users: 100,
            max_requests_per_minute: 6000,
            max_concurrent_jobs: 10,
        }
    }
}

/// Current resource consumption of a tenant.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TenantUsage {
    pub current_storage_bytes: u64,
    pub current_users: u32,
    pub current_concurrent_jobs: u32,
    #[serde(default)]
    pub current_requests_per_minute: u32,
    #[serde(default)]
    pub request_window_started_at: Option<OffsetDateTime>,
}

/// Validate all caller-controlled fields in a state payload and replace its
/// timestamps with the service/database clock. A caller cannot backdate or
/// future-date lifecycle evidence by supplying an arbitrary timestamp.
fn validate_and_stamp_lifecycle_state(
    state: TenantLifecycleState,
    now: OffsetDateTime,
) -> Result<TenantLifecycleState, TenantLifecycleError> {
    let valid_reason = |reason: &str| {
        reason.trim().chars().count() >= 8
            && reason.chars().count() <= 2048
            && !reason.chars().any(char::is_control)
    };
    let valid_region = |region: &str| {
        !region.is_empty()
            && region.len() <= 32
            && region
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    };
    match state {
        TenantLifecycleState::Suspended { reason, .. } => {
            if !valid_reason(&reason) {
                return Err(TenantLifecycleError::InvalidResource(
                    "suspension reason must be 8..2048 printable characters".into(),
                ));
            }
            Ok(TenantLifecycleState::Suspended { reason, at: now })
        }
        TenantLifecycleState::Quarantined { reason, .. } => {
            if !valid_reason(&reason) {
                return Err(TenantLifecycleError::InvalidResource(
                    "quarantine reason must be 8..2048 printable characters".into(),
                ));
            }
            Ok(TenantLifecycleState::Quarantined { reason, at: now })
        }
        TenantLifecycleState::Migrating { target_region, .. } => {
            if !valid_region(&target_region) {
                return Err(TenantLifecycleError::InvalidResource(
                    "invalid tenant migration target region".into(),
                ));
            }
            Ok(TenantLifecycleState::Migrating {
                target_region,
                started_at: now,
            })
        }
        TenantLifecycleState::Exporting { target, .. } => {
            if target.trim().is_empty()
                || target.len() > 512
                || target.chars().any(char::is_control)
            {
                return Err(TenantLifecycleError::InvalidResource(
                    "export target must be 1..512 printable characters".into(),
                ));
            }
            Ok(TenantLifecycleState::Exporting {
                target,
                started_at: now,
            })
        }
        TenantLifecycleState::Deleting { .. } => {
            Ok(TenantLifecycleState::Deleting { requested_at: now })
        }
        TenantLifecycleState::Deleted { .. } => Ok(TenantLifecycleState::Deleted { at: now }),
        TenantLifecycleState::Restoring { .. } => {
            Ok(TenantLifecycleState::Restoring { started_at: now })
        }
        TenantLifecycleState::Terminated { .. } => Ok(TenantLifecycleState::Terminated { at: now }),
        other => Ok(other),
    }
}

/// Full tenant profile with lifecycle, quota, and regional allocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TenantProfile {
    pub id: TenantId,
    pub organization_id: OrganizationId,
    pub state: TenantLifecycleState,
    pub quota: TenantQuota,
    pub usage: TenantUsage,
    pub region: String,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

impl TenantProfile {
    pub fn new(
        id: TenantId,
        organization_id: OrganizationId,
        quota: TenantQuota,
        region: String,
        now: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            organization_id,
            state: TenantLifecycleState::Requested,
            quota,
            usage: TenantUsage::default(),
            region,
            created_at: now,
            updated_at: now,
        }
    }

    /// Validates and applies a state transition according to the formal state machine.
    pub fn transition_to(
        &mut self,
        target: TenantLifecycleState,
        now: OffsetDateTime,
    ) -> Result<(), TenantLifecycleError> {
        let target = validate_and_stamp_lifecycle_state(target, now)?;
        if let TenantLifecycleState::Migrating { target_region, .. } = &target {
            if target_region == &self.region {
                return Err(TenantLifecycleError::InvalidResource(
                    "tenant migration target region must differ from its current region".into(),
                ));
            }
        }
        let valid = match (&self.state, &target) {
            (TenantLifecycleState::Requested, TenantLifecycleState::Provisioning) => true,
            (TenantLifecycleState::Provisioning, TenantLifecycleState::Active) => true,
            (TenantLifecycleState::Provisioning, TenantLifecycleState::Terminated { .. }) => true,
            (TenantLifecycleState::Active, TenantLifecycleState::Suspended { .. }) => true,
            (TenantLifecycleState::Active, TenantLifecycleState::Quarantined { .. }) => true,
            (TenantLifecycleState::Active, TenantLifecycleState::Migrating { .. }) => true,
            (TenantLifecycleState::Active, TenantLifecycleState::Exporting { .. }) => true,
            (TenantLifecycleState::Active, TenantLifecycleState::Deleting { .. }) => true,
            (TenantLifecycleState::Active, TenantLifecycleState::Terminated { .. }) => true,
            (TenantLifecycleState::Suspended { .. }, TenantLifecycleState::Active) => true,
            (TenantLifecycleState::Suspended { .. }, TenantLifecycleState::Exporting { .. }) => {
                true
            }
            (TenantLifecycleState::Suspended { .. }, TenantLifecycleState::Deleting { .. }) => true,
            (TenantLifecycleState::Suspended { .. }, TenantLifecycleState::Quarantined { .. }) => {
                true
            }
            (TenantLifecycleState::Suspended { .. }, TenantLifecycleState::Terminated { .. }) => {
                true
            }
            // Quarantine cannot be downgraded to ordinary suspension: doing so
            // would permit the generic Suspended -> Active path to bypass an
            // explicit, independently audited quarantine-release workflow.
            (TenantLifecycleState::Quarantined { .. }, TenantLifecycleState::Deleting { .. }) => {
                true
            }
            (TenantLifecycleState::Quarantined { .. }, TenantLifecycleState::Terminated { .. }) => {
                true
            }
            (TenantLifecycleState::Migrating { .. }, TenantLifecycleState::Active) => true,
            (TenantLifecycleState::Exporting { .. }, TenantLifecycleState::Active) => true,
            (TenantLifecycleState::Exporting { .. }, TenantLifecycleState::Suspended { .. }) => {
                true
            }
            (TenantLifecycleState::Exporting { .. }, TenantLifecycleState::Deleting { .. }) => true,
            (TenantLifecycleState::Deleting { .. }, TenantLifecycleState::Deleted { .. }) => true,
            (TenantLifecycleState::Deleted { .. }, TenantLifecycleState::Restoring { .. }) => true,
            (TenantLifecycleState::Restoring { .. }, TenantLifecycleState::Active) => true,
            (TenantLifecycleState::Restoring { .. }, TenantLifecycleState::Suspended { .. }) => {
                true
            }
            (TenantLifecycleState::Restoring { .. }, TenantLifecycleState::Quarantined { .. }) => {
                true
            }
            // Quarantine, deletion and termination all fail closed. A deleted tenant
            // must pass through a restore workflow; a terminated tenant is terminal.
            (TenantLifecycleState::Quarantined { .. }, TenantLifecycleState::Active) => false,
            (TenantLifecycleState::Deleted { .. }, TenantLifecycleState::Active) => false,
            (TenantLifecycleState::Terminated { .. }, _) => false,
            _ => false,
        };

        if !valid {
            return Err(TenantLifecycleError::InvalidTransition {
                from: self.state.label().to_string(),
                to: target.label().to_string(),
            });
        }

        if let (
            TenantLifecycleState::Migrating { target_region, .. },
            TenantLifecycleState::Active,
        ) = (&self.state, &target)
        {
            self.region = target_region.clone();
        }
        self.state = target;
        self.updated_at = now;
        Ok(())
    }

    /// Release a quarantined tenant into Suspended state. This is intentionally
    /// separate from `transition_to`: callers must use the durable, dual-control
    /// repository operation so quarantine cannot be cleared by a generic state
    /// transition.
    pub fn release_quarantine(
        &mut self,
        release_reason: &str,
        now: OffsetDateTime,
    ) -> Result<(), TenantLifecycleError> {
        if !matches!(self.state, TenantLifecycleState::Quarantined { .. }) {
            return Err(TenantLifecycleError::InvalidTransition {
                from: self.state.label().to_string(),
                to: TenantLifecycleState::Suspended {
                    reason: release_reason.to_owned(),
                    at: now,
                }
                .label()
                .to_string(),
            });
        }
        if release_reason.trim().chars().count() < 8
            || release_reason.chars().count() > 2048
            || release_reason.chars().any(char::is_control)
        {
            return Err(TenantLifecycleError::InvalidResource(
                "quarantine release reason must be 8..2048 printable characters".into(),
            ));
        }
        self.state = TenantLifecycleState::Suspended {
            reason: release_reason.to_owned(),
            at: now,
        };
        self.updated_at = now;
        Ok(())
    }

    /// Verifies if allocating additional resources complies with the quota limits.
    pub fn verify_quota_headroom(
        &self,
        resource: &str,
        requested: u64,
    ) -> Result<(), TenantLifecycleError> {
        if requested == 0 {
            return Err(TenantLifecycleError::InvalidResource(
                "allocation amount must be greater than zero".into(),
            ));
        }
        match resource {
            "storage_bytes" => {
                if self
                    .usage
                    .current_storage_bytes
                    .checked_add(requested)
                    .is_none_or(|total| total > self.quota.max_storage_bytes)
                {
                    return Err(TenantLifecycleError::QuotaExceeded {
                        tenant_id: self.id,
                        resource: "storage_bytes".into(),
                        limit: self.quota.max_storage_bytes,
                        current: self.usage.current_storage_bytes,
                        requested,
                    });
                }
            }
            "users" => {
                if requested > u32::MAX as u64
                    || (self.usage.current_users as u64)
                        .checked_add(requested)
                        .is_none_or(|total| total > self.quota.max_users as u64)
                {
                    return Err(TenantLifecycleError::QuotaExceeded {
                        tenant_id: self.id,
                        resource: "users".into(),
                        limit: self.quota.max_users as u64,
                        current: self.usage.current_users as u64,
                        requested,
                    });
                }
            }
            "concurrent_jobs" => {
                if requested > u32::MAX as u64
                    || (self.usage.current_concurrent_jobs as u64)
                        .checked_add(requested)
                        .is_none_or(|total| total > self.quota.max_concurrent_jobs as u64)
                {
                    return Err(TenantLifecycleError::QuotaExceeded {
                        tenant_id: self.id,
                        resource: "concurrent_jobs".into(),
                        limit: self.quota.max_concurrent_jobs as u64,
                        current: self.usage.current_concurrent_jobs as u64,
                        requested,
                    });
                }
            }
            "requests_per_minute" => {
                if requested > u32::MAX as u64
                    || (self.usage.current_requests_per_minute as u64)
                        .checked_add(requested)
                        .is_none_or(|total| total > self.quota.max_requests_per_minute as u64)
                {
                    return Err(TenantLifecycleError::QuotaExceeded {
                        tenant_id: self.id,
                        resource: "requests_per_minute".into(),
                        limit: self.quota.max_requests_per_minute as u64,
                        current: self.usage.current_requests_per_minute as u64,
                        requested,
                    });
                }
            }
            _ => return Err(TenantLifecycleError::InvalidResource(resource.to_string())),
        }
        Ok(())
    }

    /// Allocate a resource against this profile using checked arithmetic.
    /// Mutates a candidate copy and commits it only after all checks pass, so
    /// failed allocations never partially reset a quota window or counters.
    pub fn allocate_resource(
        &mut self,
        resource: &str,
        amount: u64,
        now: OffsetDateTime,
    ) -> Result<(), TenantLifecycleError> {
        if !matches!(self.state, TenantLifecycleState::Active) {
            return Err(TenantLifecycleError::Suspended(
                self.id,
                format!(
                    "Tenant is in state '{}', cannot allocate resources",
                    self.state.label()
                ),
            ));
        }
        if amount == 0 {
            return Err(TenantLifecycleError::InvalidResource(
                "allocation amount must be greater than zero".into(),
            ));
        }
        let mut candidate = self.clone();
        if resource == "requests_per_minute" {
            let window_expired = candidate
                .usage
                .request_window_started_at
                .is_none_or(|started| now - started >= time::Duration::minutes(1));
            if window_expired {
                candidate.usage.current_requests_per_minute = 0;
                candidate.usage.request_window_started_at = Some(now);
            }
        }
        candidate.verify_quota_headroom(resource, amount)?;
        match resource {
            "storage_bytes" => {
                candidate.usage.current_storage_bytes = candidate
                    .usage
                    .current_storage_bytes
                    .checked_add(amount)
                    .ok_or_else(|| {
                        TenantLifecycleError::InvalidResource("storage counter overflow".into())
                    })?;
            }
            "users" => {
                let amount = u32::try_from(amount).map_err(|_| {
                    TenantLifecycleError::InvalidResource("user allocation exceeds u32".into())
                })?;
                candidate.usage.current_users = candidate
                    .usage
                    .current_users
                    .checked_add(amount)
                    .ok_or_else(|| {
                    TenantLifecycleError::InvalidResource("user counter overflow".into())
                })?;
            }
            "concurrent_jobs" => {
                let amount = u32::try_from(amount).map_err(|_| {
                    TenantLifecycleError::InvalidResource("job allocation exceeds u32".into())
                })?;
                candidate.usage.current_concurrent_jobs = candidate
                    .usage
                    .current_concurrent_jobs
                    .checked_add(amount)
                    .ok_or_else(|| {
                        TenantLifecycleError::InvalidResource("job counter overflow".into())
                    })?;
            }
            "requests_per_minute" => {
                let amount = u32::try_from(amount).map_err(|_| {
                    TenantLifecycleError::InvalidResource("request allocation exceeds u32".into())
                })?;
                candidate.usage.current_requests_per_minute = candidate
                    .usage
                    .current_requests_per_minute
                    .checked_add(amount)
                    .ok_or_else(|| {
                        TenantLifecycleError::InvalidResource("request counter overflow".into())
                    })?;
            }
            _ => return Err(TenantLifecycleError::InvalidResource(resource.to_string())),
        }
        candidate.updated_at = now;
        *self = candidate;
        Ok(())
    }

    /// Release previously allocated resources. Releases are allowed in
    /// non-active lifecycle states so cleanup can proceed after suspension,
    /// quarantine or deletion has started. Request-rate metering is not
    /// reversible; it expires only with its fixed window.
    pub fn release_resource(
        &mut self,
        resource: &str,
        amount: u64,
        now: OffsetDateTime,
    ) -> Result<(), TenantLifecycleError> {
        if amount == 0 {
            return Err(TenantLifecycleError::InvalidResource(
                "release amount must be greater than zero".into(),
            ));
        }
        let mut candidate = self.clone();
        let current = match resource {
            "storage_bytes" => candidate.usage.current_storage_bytes,
            "users" => candidate.usage.current_users as u64,
            "concurrent_jobs" => candidate.usage.current_concurrent_jobs as u64,
            "requests_per_minute" => {
                return Err(TenantLifecycleError::InvalidResource(
                    "requests_per_minute is immutable metering and cannot be released".into(),
                ))
            }
            _ => return Err(TenantLifecycleError::InvalidResource(resource.to_string())),
        };
        if amount > current {
            return Err(TenantLifecycleError::ResourceUnderflow {
                tenant_id: self.id,
                resource: resource.to_string(),
                current,
                requested: amount,
            });
        }
        match resource {
            "storage_bytes" => candidate.usage.current_storage_bytes -= amount,
            "users" => {
                candidate.usage.current_users -= u32::try_from(amount).map_err(|_| {
                    TenantLifecycleError::InvalidResource("user release exceeds u32".into())
                })?
            }
            "concurrent_jobs" => {
                candidate.usage.current_concurrent_jobs -= u32::try_from(amount).map_err(|_| {
                    TenantLifecycleError::InvalidResource("job release exceeds u32".into())
                })?
            }
            _ => unreachable!("resource was checked above"),
        }
        candidate.updated_at = now;
        *self = candidate;
        Ok(())
    }
}

/// Service port for managing tenant lifecycle and resource bounds.
#[allow(async_fn_in_trait)]
pub trait TenantLifecycleService: Send + Sync {
    async fn request_tenant(
        &self,
        tenant_id: TenantId,
        organization_id: OrganizationId,
        quota: TenantQuota,
        region: String,
    ) -> Result<TenantProfile, TenantLifecycleError>;

    async fn get_tenant(&self, tenant_id: &TenantId)
        -> Result<TenantProfile, TenantLifecycleError>;

    async fn transition(
        &self,
        tenant_id: &TenantId,
        target_state: TenantLifecycleState,
    ) -> Result<(), TenantLifecycleError>;

    async fn allocate_resource(
        &self,
        tenant_id: &TenantId,
        resource: &str,
        amount: u64,
    ) -> Result<(), TenantLifecycleError>;

    async fn release_resource(
        &self,
        tenant_id: &TenantId,
        resource: &str,
        amount: u64,
    ) -> Result<(), TenantLifecycleError>;
}

/// In-memory concurrent implementation of tenant lifecycle service for testing and isolation.
#[derive(Debug, Default, Clone)]
pub struct InMemoryTenantLifecycleService {
    tenants: Arc<RwLock<HashMap<TenantId, TenantProfile>>>,
}

impl InMemoryTenantLifecycleService {
    pub fn new() -> Self {
        Self::default()
    }
}

impl TenantLifecycleService for InMemoryTenantLifecycleService {
    async fn request_tenant(
        &self,
        tenant_id: TenantId,
        organization_id: OrganizationId,
        quota: TenantQuota,
        region: String,
    ) -> Result<TenantProfile, TenantLifecycleError> {
        if region.is_empty()
            || region.len() > 32
            || !region
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(TenantLifecycleError::InvalidResource(
                "invalid tenant region".into(),
            ));
        }
        if quota.max_users == 0
            || quota.max_storage_bytes == 0
            || quota.max_requests_per_minute == 0
            || quota.max_concurrent_jobs == 0
        {
            return Err(TenantLifecycleError::InvalidResource(
                "all tenant quotas must be positive".into(),
            ));
        }
        let now = OffsetDateTime::now_utc();
        let profile = TenantProfile::new(tenant_id, organization_id, quota, region, now);

        let mut lock = self
            .tenants
            .write()
            .map_err(|e| TenantLifecycleError::Storage(e.to_string()))?;
        if lock.contains_key(&tenant_id) {
            return Err(TenantLifecycleError::AlreadyExists(tenant_id));
        }
        lock.insert(tenant_id, profile.clone());
        Ok(profile)
    }

    async fn get_tenant(
        &self,
        tenant_id: &TenantId,
    ) -> Result<TenantProfile, TenantLifecycleError> {
        let lock = self
            .tenants
            .read()
            .map_err(|e| TenantLifecycleError::Storage(e.to_string()))?;
        lock.get(tenant_id)
            .cloned()
            .ok_or(TenantLifecycleError::NotFound(*tenant_id))
    }

    async fn transition(
        &self,
        tenant_id: &TenantId,
        target_state: TenantLifecycleState,
    ) -> Result<(), TenantLifecycleError> {
        let mut lock = self
            .tenants
            .write()
            .map_err(|e| TenantLifecycleError::Storage(e.to_string()))?;
        let profile = lock
            .get_mut(tenant_id)
            .ok_or(TenantLifecycleError::NotFound(*tenant_id))?;
        let now = OffsetDateTime::now_utc();
        profile.transition_to(target_state, now)
    }

    async fn allocate_resource(
        &self,
        tenant_id: &TenantId,
        resource: &str,
        amount: u64,
    ) -> Result<(), TenantLifecycleError> {
        let mut lock = self
            .tenants
            .write()
            .map_err(|e| TenantLifecycleError::Storage(e.to_string()))?;
        let profile = lock
            .get_mut(tenant_id)
            .ok_or(TenantLifecycleError::NotFound(*tenant_id))?;

        if !matches!(profile.state, TenantLifecycleState::Active) {
            return Err(TenantLifecycleError::Suspended(
                *tenant_id,
                format!(
                    "Tenant is in state '{}', cannot allocate resources",
                    profile.state.label()
                ),
            ));
        }

        let now = OffsetDateTime::now_utc();
        profile.allocate_resource(resource, amount, now)
    }

    async fn release_resource(
        &self,
        tenant_id: &TenantId,
        resource: &str,
        amount: u64,
    ) -> Result<(), TenantLifecycleError> {
        let mut lock = self
            .tenants
            .write()
            .map_err(|e| TenantLifecycleError::Storage(e.to_string()))?;
        let profile = lock
            .get_mut(tenant_id)
            .ok_or(TenantLifecycleError::NotFound(*tenant_id))?;
        let now = OffsetDateTime::now_utc();
        profile.release_resource(resource, amount, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> TenantProfile {
        TenantProfile::new(
            TenantId::new(),
            OrganizationId::new(),
            TenantQuota::default(),
            "in".into(),
            OffsetDateTime::now_utc(),
        )
    }

    #[test]
    fn lifecycle_requires_ordered_provisioning_and_quarantine_cannot_activate_directly() {
        let now = OffsetDateTime::now_utc();
        let mut profile = profile();
        assert!(profile
            .transition_to(TenantLifecycleState::Active, now)
            .is_err());
        profile
            .transition_to(TenantLifecycleState::Provisioning, now)
            .unwrap();
        profile
            .transition_to(TenantLifecycleState::Active, now)
            .unwrap();
        profile
            .transition_to(
                TenantLifecycleState::Quarantined {
                    reason: "security incident".into(),
                    at: now,
                },
                now,
            )
            .unwrap();
        assert!(profile
            .transition_to(TenantLifecycleState::Active, now)
            .is_err());
        assert!(profile
            .transition_to(
                TenantLifecycleState::Suspended {
                    reason: "containment review".into(),
                    at: now
                },
                now
            )
            .is_err());
        // A separate persisted approval/release workflow is intentionally
        // required; the in-memory transition API has no authority to clear it.
    }

    #[test]
    fn quota_math_is_checked_and_unknown_resources_fail_closed() {
        let mut profile = profile();
        profile.usage.current_storage_bytes = u64::MAX;
        profile.quota.max_storage_bytes = u64::MAX;
        assert!(matches!(
            profile.verify_quota_headroom("storage_bytes", 1),
            Err(TenantLifecycleError::QuotaExceeded { .. })
        ));
        assert!(matches!(
            profile.verify_quota_headroom("not_a_resource", 1),
            Err(TenantLifecycleError::InvalidResource(_))
        ));
        assert!(matches!(
            profile.verify_quota_headroom("users", 0),
            Err(TenantLifecycleError::InvalidResource(_))
        ));
    }

    #[test]
    fn resource_release_is_allowed_during_cleanup_but_cannot_underflow_or_refund_rpm() {
        let now = OffsetDateTime::now_utc();
        let mut profile = profile();
        profile
            .transition_to(TenantLifecycleState::Provisioning, now)
            .unwrap();
        profile
            .transition_to(TenantLifecycleState::Active, now)
            .unwrap();
        profile
            .allocate_resource("storage_bytes", 100, now)
            .unwrap();
        profile.allocate_resource("users", 2, now).unwrap();
        profile
            .allocate_resource("requests_per_minute", 5, now)
            .unwrap();
        profile
            .transition_to(
                TenantLifecycleState::Suspended {
                    reason: "abuse investigation".into(),
                    at: now,
                },
                now,
            )
            .unwrap();

        profile.release_resource("storage_bytes", 40, now).unwrap();
        assert_eq!(profile.usage.current_storage_bytes, 60);
        assert!(matches!(
            profile.release_resource("users", 3, now),
            Err(TenantLifecycleError::ResourceUnderflow { .. })
        ));
        assert!(matches!(
            profile.release_resource("requests_per_minute", 1, now),
            Err(TenantLifecycleError::InvalidResource(_))
        ));
        assert_eq!(profile.usage.current_users, 2);
        assert_eq!(profile.usage.current_requests_per_minute, 5);
    }

    #[test]
    fn deletion_requires_a_terminal_deleted_state_and_restore_path() {
        let now = OffsetDateTime::now_utc();
        let mut profile = profile();
        profile
            .transition_to(TenantLifecycleState::Provisioning, now)
            .unwrap();
        profile
            .transition_to(TenantLifecycleState::Active, now)
            .unwrap();
        profile
            .transition_to(TenantLifecycleState::Deleting { requested_at: now }, now)
            .unwrap();
        profile
            .transition_to(TenantLifecycleState::Deleted { at: now }, now)
            .unwrap();
        assert!(profile
            .transition_to(TenantLifecycleState::Active, now)
            .is_err());
        profile
            .transition_to(TenantLifecycleState::Restoring { started_at: now }, now)
            .unwrap();
        profile
            .transition_to(
                TenantLifecycleState::Quarantined {
                    reason: "restore validation".into(),
                    at: now,
                },
                now,
            )
            .unwrap();
        assert!(profile
            .transition_to(TenantLifecycleState::Active, now)
            .is_err());
    }
}

/// Versioned durable lifecycle aggregate returned by database-backed stores.
/// `revision` advances in the same transaction as its immutable event and
/// idempotency receipt; it is not the in-memory profile timestamp.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionedTenantLifecycle {
    pub profile: TenantProfile,
    pub revision: u64,
}

/// Actor-attributed creation request for the durable tenant lifecycle ledger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateTenantLifecycleCommand {
    pub profile: TenantProfile,
    pub actor: kernel::identity::PrincipalId,
    pub operation_key: String,
    pub reason: String,
}

/// Actor-attributed resource allocation with optimistic concurrency and
/// idempotency. The resource name is restricted to the known quota dimensions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllocateTenantResourceCommand {
    pub tenant_id: TenantId,
    pub actor: kernel::identity::PrincipalId,
    pub operation_key: String,
    pub expected_revision: u64,
    pub resource: String,
    pub amount: u64,
    pub reason: String,
}

/// Actor-attributed resource release with optimistic concurrency and
/// idempotency. Releases never affect request-rate metering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseTenantResourceCommand {
    pub tenant_id: TenantId,
    pub actor: kernel::identity::PrincipalId,
    pub operation_key: String,
    pub expected_revision: u64,
    pub resource: String,
    pub amount: u64,
    pub reason: String,
}

/// Actor-attributed transition request for the durable tenant lifecycle ledger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransitionTenantLifecycleCommand {
    pub tenant_id: TenantId,
    pub actor: kernel::identity::PrincipalId,
    pub operation_key: String,
    pub expected_revision: u64,
    pub reason: String,
    pub target_state: TenantLifecycleState,
}

/// Two-person quarantine release. The requester and approver are both
/// recorded; they must be different authenticated principals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseTenantQuarantineCommand {
    pub tenant_id: TenantId,
    pub actor: kernel::identity::PrincipalId,
    pub approver: kernel::identity::PrincipalId,
    pub operation_key: String,
    pub expected_revision: u64,
    pub reason: String,
}

/// Durable lifecycle persistence port. Implementations MUST commit the
/// aggregate mutation, immutable event, and idempotency receipt atomically.
/// Database time, not caller wall-clock time, is authoritative for transitions.
#[allow(async_fn_in_trait)]
pub trait DurableTenantLifecycleRepository: Send + Sync {
    async fn create_requested(
        &self,
        command: CreateTenantLifecycleCommand,
    ) -> Result<VersionedTenantLifecycle, TenantLifecycleError>;

    async fn get_versioned(
        &self,
        tenant_id: &TenantId,
    ) -> Result<VersionedTenantLifecycle, TenantLifecycleError>;

    async fn transition_durable(
        &self,
        command: TransitionTenantLifecycleCommand,
    ) -> Result<VersionedTenantLifecycle, TenantLifecycleError>;

    async fn allocate_resource_durable(
        &self,
        command: AllocateTenantResourceCommand,
    ) -> Result<VersionedTenantLifecycle, TenantLifecycleError>;

    async fn release_resource_durable(
        &self,
        command: ReleaseTenantResourceCommand,
    ) -> Result<VersionedTenantLifecycle, TenantLifecycleError>;

    async fn release_quarantine_durable(
        &self,
        command: ReleaseTenantQuarantineCommand,
    ) -> Result<VersionedTenantLifecycle, TenantLifecycleError>;
}

/// Validate caller-supplied operation metadata shared by SQL adapters.
pub fn validate_lifecycle_operation(
    operation_key: &str,
    action: &str,
    reason: &str,
    actor: kernel::identity::PrincipalId,
) -> Result<(), TenantLifecycleError> {
    let valid_key = !operation_key.is_empty()
        && operation_key.len() <= 128
        && operation_key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b));
    if !valid_key {
        return Err(TenantLifecycleError::InvalidResource(
            "operation key must be 1..128 ASCII alphanumeric or . _ : - characters".into(),
        ));
    }
    if action.trim().is_empty()
        || action.len() > 48
        || !action
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
    {
        return Err(TenantLifecycleError::InvalidResource(
            "invalid lifecycle action".into(),
        ));
    }
    if reason.trim().chars().count() < 8
        || reason.chars().count() > 2048
        || reason.chars().any(char::is_control)
    {
        return Err(TenantLifecycleError::InvalidResource(
            "lifecycle reason must be 8..2048 printable characters".into(),
        ));
    }
    if actor.is_anonymous() || actor == kernel::identity::PrincipalId::system() {
        return Err(TenantLifecycleError::InvalidResource(
            "lifecycle operation requires an authenticated non-system actor".into(),
        ));
    }
    Ok(())
}

/// Stable lowercase state discriminator used by the database constraints.
pub fn tenant_lifecycle_state_key(state: &TenantLifecycleState) -> &'static str {
    match state {
        TenantLifecycleState::Requested => "requested",
        TenantLifecycleState::Provisioning => "provisioning",
        TenantLifecycleState::Active => "active",
        TenantLifecycleState::Suspended { .. } => "suspended",
        TenantLifecycleState::Quarantined { .. } => "quarantined",
        TenantLifecycleState::Migrating { .. } => "migrating",
        TenantLifecycleState::Exporting { .. } => "exporting",
        TenantLifecycleState::Deleting { .. } => "deleting",
        TenantLifecycleState::Deleted { .. } => "deleted",
        TenantLifecycleState::Restoring { .. } => "restoring",
        TenantLifecycleState::Terminated { .. } => "terminated",
    }
}
