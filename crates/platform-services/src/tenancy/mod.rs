//! Multi-tenant context, resolution, and boundary policies.

pub mod elevation_admin;
pub mod kill_switch;
pub mod lifecycle;
pub mod lifecycle_admin;
pub mod membership;
pub mod tenant_context;
pub mod tenant_policy;
pub mod tenant_resolver;

pub use elevation_admin::TenantElevationAdministrationService;
pub use kill_switch::{TenantKillSwitchRegistry, TenantStatus};
pub use lifecycle::{
    tenant_lifecycle_action, tenant_lifecycle_state_key, validate_lifecycle_operation,
    validate_lifecycle_state_reason, AllocateTenantResourceCommand, CreateTenantLifecycleCommand,
    DurableTenantLifecycleRepository, InMemoryTenantLifecycleService,
    ReleaseTenantQuarantineCommand, ReleaseTenantResourceCommand, TenantLifecycleError,
    TenantLifecycleService, TenantLifecycleState, TenantProfile, TenantQuota, TenantUsage,
    TransitionTenantLifecycleCommand, VersionedTenantLifecycle,
};
pub use lifecycle_admin::TenantLifecycleAdministrationService;
pub use membership::{
    require_membership, AppError as KernelAppError, MembershipAuthority, PrincipalId, TenantId,
};
pub use tenant_context::TenantContext;
pub use tenant_policy::TenantPolicy;
// `confirm` and `selection_hint` travel with the resolver: the point of the split
// is that a host can read a hint without ever being handed an authority.
pub use tenant_resolver::{confirm, selection_hint, TenantResolver};
