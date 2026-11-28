//! Capabilities, Permissions, and Lifecycle States for Extensions (P18.1).

use crate::extension::identity::ExtensionId;
use crate::identity::TenantId;
use serde::{Deserialize, Serialize};

/// Granular system capabilities that an extension can declare or request.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExtensionCapability {
    DatabaseRead,
    DatabaseWrite,
    NetworkEgress { hosts: Vec<String> },
    FilesystemRead { paths: Vec<String> },
    SecretAccess { keys: Vec<String> },
    Custom(String),
}

/// Scope of a granted permission.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PermissionScope {
    Global,
    Tenant(TenantId),
}

/// Explicit permission granted by an administrator or tenant policy.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ExtensionPermission {
    pub extension_id: ExtensionId,
    pub capability: ExtensionCapability,
    pub scope: PermissionScope,
    pub granted: bool,
}

impl ExtensionPermission {
    pub fn new(
        extension_id: ExtensionId,
        capability: ExtensionCapability,
        scope: PermissionScope,
        granted: bool,
    ) -> Self {
        Self {
            extension_id,
            capability,
            scope,
            granted,
        }
    }
}

/// Declared dependency on another extension package.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ExtensionDependency {
    pub extension_id: ExtensionId,
    pub version_req: String,
    pub optional: bool,
}

impl ExtensionDependency {
    pub fn required(extension_id: ExtensionId, version_req: impl Into<String>) -> Self {
        Self {
            extension_id,
            version_req: version_req.into(),
            optional: false,
        }
    }

    pub fn optional(extension_id: ExtensionId, version_req: impl Into<String>) -> Self {
        Self {
            extension_id,
            version_req: version_req.into(),
            optional: true,
        }
    }
}

/// Full durable lifecycle state of an enterprise extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExtensionLifecycleState {
    Draft,
    Staged,
    Installed,
    Activated,
    Suspended,
    Quarantined,
    Revoked,
    Retired,
}
