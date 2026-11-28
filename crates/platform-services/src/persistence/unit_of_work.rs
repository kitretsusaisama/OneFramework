//! Coordinates multiple repository operations inside an atomic transaction.

use super::transaction::Transaction;
use kernel::error::AppError;

pub struct UnitOfWork;

impl UnitOfWork {
    pub async fn execute_transaction<F, Fut, T>(
        tx: Box<dyn Transaction>,
        operation: F,
    ) -> Result<T, AppError>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<T, AppError>>,
    {
        match operation().await {
            Ok(val) => {
                tx.commit().await?;
                Ok(val)
            }
            Err(e) => {
                let _ = tx.rollback().await;
                Err(e)
            }
        }
    }
}
