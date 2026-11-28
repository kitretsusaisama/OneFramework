//! Caching subsystem with SingleFlight stampede protection and composite tenant keys.

pub mod singleflight;

pub use singleflight::{CompositeCacheKey, SingleFlight};

#[cfg(any(feature = "mysql", feature = "postgres"))]
pub mod verified_tenant;

#[cfg(any(feature = "mysql", feature = "postgres"))]
pub use verified_tenant::{VerifiedTenantCacheHandle, VerifiedTenantCacheResolver};

