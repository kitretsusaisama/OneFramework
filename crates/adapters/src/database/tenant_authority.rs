//! Production composition for KF10 durable tenant authority services.
//!
//! Hosts should construct one of these bundles with their authenticated
//! authorization port rather than independently selecting an in-memory
//! lifecycle/elevation store. The bundle owns SQL-backed façades only.

use std::sync::Arc;

use eghil_contracts::AuthorizationPort;
use platform_services::{
    TenantElevationAdministrationService, TenantLifecycleAdministrationService,
};

#[cfg(feature = "postgres")]
pub struct PgTenantAuthorityServices {
    pub lifecycle: TenantLifecycleAdministrationService<
        super::postgres::tenant_lifecycle::PgTenantLifecycleRepository,
    >,
    pub elevation: TenantElevationAdministrationService<
        super::postgres::elevationstore::PgElevationRepository,
    >,
}

#[cfg(feature = "postgres")]
impl PgTenantAuthorityServices {
    pub fn new(pool: super::postgres::PgPool, authorization: Arc<dyn AuthorizationPort>) -> Self {
        let lifecycle_repository = Arc::new(
            super::postgres::tenant_lifecycle::PgTenantLifecycleRepository::new(pool.clone()),
        );
        let elevation_repository = Arc::new(
            super::postgres::elevationstore::PgElevationRepository::new(pool),
        );
        Self {
            lifecycle: TenantLifecycleAdministrationService::new(
                lifecycle_repository,
                authorization.clone(),
            ),
            elevation: TenantElevationAdministrationService::new(
                elevation_repository,
                authorization,
            ),
        }
    }
}

#[cfg(feature = "mysql")]
pub struct MySqlTenantAuthorityServices {
    pub lifecycle: TenantLifecycleAdministrationService<
        super::mysql::tenant_lifecycle::MySqlTenantLifecycleRepository,
    >,
    pub elevation: TenantElevationAdministrationService<
        super::mysql::elevationstore::MySqlElevationRepository,
    >,
}

#[cfg(feature = "mysql")]
impl MySqlTenantAuthorityServices {
    pub fn new(pool: super::mysql::MySqlPool, authorization: Arc<dyn AuthorizationPort>) -> Self {
        let lifecycle_repository = Arc::new(
            super::mysql::tenant_lifecycle::MySqlTenantLifecycleRepository::new(pool.clone()),
        );
        let elevation_repository = Arc::new(
            super::mysql::elevationstore::MySqlElevationRepository::new(pool),
        );
        Self {
            lifecycle: TenantLifecycleAdministrationService::new(
                lifecycle_repository,
                authorization.clone(),
            ),
            elevation: TenantElevationAdministrationService::new(
                elevation_repository,
                authorization,
            ),
        }
    }
}
