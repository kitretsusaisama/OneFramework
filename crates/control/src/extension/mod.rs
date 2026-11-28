//! Enterprise Extension Registry, Distribution, and Governance (P18.7, P18.8, P18.9, P18.11, P18.12, P18.13).

pub mod dependency;
pub mod lifecycle;
pub mod registry;
pub mod revocation;
pub mod tenant;
pub mod upgrade;

pub use dependency::{DependencyNode, DependencyResolver};
pub use lifecycle::{ExtensionLifecycleManager, LifecycleRecord};
pub use registry::{EnterpriseExtensionRegistry, ExtensionPackage};
pub use revocation::{ExtensionRevocationCoordinator, RevocationRecord};
pub use tenant::{TenantExtensionGovernor, TenantExtensionPolicy};
pub use upgrade::{ExtensionUpgradeCoordinator, ExtensionUpgradePlan, UpgradePhase};
