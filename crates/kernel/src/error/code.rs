//! Stable machine-readable error codes. Public API — append-only.

pub const VALIDATION: &str = "ERR_VALIDATION";
pub const UNAUTHENTICATED: &str = "AUTH_UNAUTHENTICATED";
pub const DENIED: &str = "AUTH_DENIED";
pub const STALE_REVISION: &str = "AUTH_STALE_REVISION";
pub const NOT_FOUND: &str = "ERR_NOT_FOUND";
pub const NOT_ACCEPTABLE: &str = "ERR_NOT_ACCEPTABLE";
pub const CONFLICT: &str = "ERR_CONFLICT";
pub const WORKFLOW: &str = "ERR_WORKFLOW";
pub const CAP_LIMIT_EXCEEDED: &str = "LIMIT_EXCEEDED";
pub const ELEVATION_REQUIRED: &str = "SEC_ELEVATION_REQUIRED";
pub const PERSISTENCE_FAILURE: &str = "DB_ERROR";
pub const EXTERNAL_SERVICE: &str = "EXT_ERROR";
pub const INTERNAL: &str = "ERR_INTERNAL";
pub const NOT_IMPLEMENTED: &str = "ERR_NOT_IMPLEMENTED";
pub const DEADLINE_EXCEEDED: &str = "ERR_DEADLINE_EXCEEDED";
pub const CANCELLED: &str = "ERR_CANCELLED";
pub const BOOT_FAILURE: &str = "ERR_BOOT_FAILURE";
pub const MAINTENANCE: &str = "ERR_MAINTENANCE";
