//! Seeders (item 20, L19): named, idempotent data-population routines.
//! Shared registry & report live in [`eghil_adapter_kit::seeders`].

pub use eghil_adapter_kit::seeders::{BoxFuture, SeedReport, Seeder};
use eghil_foundation::AppError;
use sqlx::MySqlPool;

pub type SeederRegistry = eghil_adapter_kit::seeders::SeederRegistry<MySqlPool>;

/// Framework demo seeder: idempotent development tenant. The deterministic
/// id plus the guarded insert keeps reruns no-op.
pub struct DevTenantSeeder;

impl DevTenantSeeder {
    /// Stable, printed-in-docs id for the dev tenant.
    pub const TENANT_ID: uuid::Uuid =
        uuid::Uuid::from_u128(0x0195_8f62_0000_7000_8000_0000_0000_00a1);
}

impl Seeder<MySqlPool> for DevTenantSeeder {
    fn name(&self) -> &str {
        "dev-tenant"
    }

    fn run<'a>(&'a self, pool: &'a MySqlPool) -> BoxFuture<'a, Result<SeedReport, AppError>> {
        Box::pin(async move {
            let result = sqlx::query(
                "INSERT INTO tenants (id, slug, name, status, plan)
                 SELECT ?, 'dev', 'Development Tenant', 'active', 'standard'
                 FROM DUAL WHERE NOT EXISTS (SELECT 1 FROM tenants WHERE slug = 'dev')",
            )
            .bind(Self::TENANT_ID)
            .execute(pool)
            .await
            .map_err(|e| AppError::persistence(format!("dev-tenant seed: {e}")))?;
            let inserted = result.rows_affected();
            Ok(SeedReport {
                inserted,
                skipped: u64::from(inserted == 0),
            })
        })
    }
}
