//! Canonical Extension Domain Contracts and Primitives (P18.1, P18.2).

pub mod capability;
pub mod error;
pub mod identity;
pub mod manifest;

pub use capability::{
    ExtensionCapability, ExtensionDependency, ExtensionLifecycleState, ExtensionPermission,
    PermissionScope,
};
pub use error::ExtensionError;
pub use identity::{
    AbiVersion, ExtensionCertificationId, ExtensionId, ExtensionInstanceId, ExtensionRegistryId,
    ExtensionVersion, ManifestVersion, PackageDigest, PublisherId,
};
pub use manifest::{ExtensionManifestSpec, ManifestValidator};
