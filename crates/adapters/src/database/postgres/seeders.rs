//! Seeders (item 20, L19): named, idempotent data-population routines.
//! Shared registry & report live in [`eghil_adapter_kit::seeders`].

pub use eghil_adapter_kit::seeders::{BoxFuture, SeedReport, Seeder};
use eghil_foundation::AppError;
use sqlx::PgPool;

pub type SeederRegistry = eghil_adapter_kit::seeders::SeederRegistry<PgPool>;

/// Framework demo seeder: idempotent development tenant. The deterministic
/// id plus ON CONFLICT DO NOTHING keeps reruns no-op.
pub struct DevTenantSeeder;

impl DevTenantSeeder {
    /// Stable, printed-in-docs id for the dev tenant.
    pub const TENANT_ID: uuid::Uuid =
        uuid::Uuid::from_u128(0x0195_8f62_0000_7000_8000_0000_0000_00a1);
}

impl Seeder<PgPool> for DevTenantSeeder {
    fn name(&self) -> &str {
        "dev-tenant"
    }

    fn run<'a>(&'a self, pool: &'a PgPool) -> BoxFuture<'a, Result<SeedReport, AppError>> {
        Box::pin(async move {
            let result = sqlx::query(
                "INSERT INTO tenants (id, slug, name, status, plan)
                 VALUES ($1, 'dev', 'Development Tenant', 'active', 'standard')
                 ON CONFLICT (slug) DO NOTHING",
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct FakeSeeder {
        name: &'static str,
        rows: u64,
    }

    impl Seeder<PgPool> for FakeSeeder {
        fn name(&self) -> &str {
            self.name
        }

        fn run<'a>(&'a self, _pool: &'a PgPool) -> BoxFuture<'a, Result<SeedReport, AppError>> {
            Box::pin(async move {
                Ok(SeedReport {
                    inserted: self.rows,
                    skipped: 0,
                })
            })
        }
    }

    fn lazy_pool() -> PgPool {
        sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://localhost/eghil_test")
            .expect("lazy pool must build")
    }

    #[tokio::test]
    async fn registry_runs_in_registration_order() {
        let mut reg = SeederRegistry::new();
        reg.register(Arc::new(FakeSeeder { name: "a", rows: 1 }))
            .unwrap();
        reg.register(Arc::new(FakeSeeder { name: "b", rows: 2 }))
            .unwrap();
        assert!(reg
            .register(Arc::new(FakeSeeder { name: "a", rows: 9 }))
            .is_err());
        assert_eq!(reg.names(), vec!["a", "b"]);

        let pool = lazy_pool();
        let results = reg.run(&pool, None).await.unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(
            results[0],
            (
                "a".to_string(),
                SeedReport {
                    inserted: 1,
                    skipped: 0
                }
            )
        );
        assert_eq!(
            results[1],
            (
                "b".to_string(),
                SeedReport {
                    inserted: 2,
                    skipped: 0
                }
            )
        );
    }

    #[tokio::test]
    async fn registry_filters_and_rejects_unknown_names() {
        let mut reg = SeederRegistry::new();
        reg.register(Arc::new(FakeSeeder { name: "a", rows: 1 }))
            .unwrap();
        reg.register(Arc::new(FakeSeeder { name: "b", rows: 2 }))
            .unwrap();
        let pool = lazy_pool();

        let only = vec!["b".to_string()];
        let results = reg.run(&pool, Some(&only)).await.unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].0, "b");

        let missing = vec!["ghost".to_string()];
        assert!(reg.run(&pool, Some(&missing)).await.is_err());
    }
}
