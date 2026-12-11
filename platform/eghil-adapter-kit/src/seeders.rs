//! Generic seeder framework (`P5.1.1c` pilot).

use std::sync::Arc;

pub use eghil_foundation::futures::BoxFuture;
use eghil_foundation::AppError;

/// Outcome of one seeder pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeedReport {
    pub inserted: u64,
    pub skipped: u64,
}

/// One named seeding routine parameterized over its database handle `C`.
pub trait Seeder<C: Sync>: Send + Sync {
    fn name(&self) -> &str;
    fn run<'a>(&'a self, ctx: &'a C) -> BoxFuture<'a, Result<SeedReport, AppError>>;
}

/// Ordered registry; runs seeders in registration order and stops at first error.
pub struct SeederRegistry<C: Sync> {
    seeders: Vec<Arc<dyn Seeder<C>>>,
}

impl<C: Sync> Default for SeederRegistry<C> {
    fn default() -> Self {
        Self {
            seeders: Vec::new(),
        }
    }
}

impl<C: Sync> SeederRegistry<C> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, seeder: Arc<dyn Seeder<C>>) -> Result<(), AppError> {
        if self.seeders.iter().any(|s| s.name() == seeder.name()) {
            return Err(AppError::validation(format!(
                "seeder registered twice: {}",
                seeder.name()
            )));
        }
        self.seeders.push(seeder);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Seeder<C>>> {
        self.seeders.iter().find(|s| s.name() == name).cloned()
    }

    pub fn names(&self) -> Vec<&str> {
        self.seeders.iter().map(|s| s.name()).collect()
    }

    /// Run all (or only the requested) seeders in registration order.
    pub async fn run(
        &self,
        ctx: &C,
        only: Option<&[String]>,
    ) -> Result<Vec<(String, SeedReport)>, AppError> {
        if let Some(only) = only {
            for name in only {
                if self.get(name).is_none() {
                    return Err(AppError::not_found(format!("seeder {name}")));
                }
            }
        }
        let mut reports = Vec::new();
        for seeder in &self.seeders {
            if let Some(filter) = only {
                if !filter.iter().any(|n| n == seeder.name()) {
                    continue;
                }
            }
            let report = seeder
                .run(ctx)
                .await
                .map_err(|e| e.with_meta("seeder", seeder.name().to_string()))?;
            tracing::info!(
                seeder = seeder.name(),
                inserted = report.inserted,
                skipped = report.skipped,
                "seed pass"
            );
            reports.push((seeder.name().to_string(), report));
        }
        Ok(reports)
    }
}
