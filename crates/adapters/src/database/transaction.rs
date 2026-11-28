//! Transaction implementations (in-memory and PostgreSQL).

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex;

use kernel::error::AppError;
use platform_services::persistence::Transaction;

/// In-memory transaction implementation for unit testing and local development.
pub struct InMemoryTransaction {
    committed: Arc<AtomicBool>,
    rolled_back: Arc<AtomicBool>,
    savepoints: Arc<Mutex<Vec<String>>>,
}

impl Default for InMemoryTransaction {
    fn default() -> Self {
        Self::new()
    }
}

impl InMemoryTransaction {
    pub fn new() -> Self {
        Self {
            committed: Arc::new(AtomicBool::new(false)),
            rolled_back: Arc::new(AtomicBool::new(false)),
            savepoints: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn is_committed(&self) -> bool {
        self.committed.load(Ordering::SeqCst)
    }

    pub fn is_rolled_back(&self) -> bool {
        self.rolled_back.load(Ordering::SeqCst)
    }

    pub async fn active_savepoints(&self) -> Vec<String> {
        let lock = self.savepoints.lock().await;
        lock.clone()
    }
}

impl Transaction for InMemoryTransaction {
    fn commit(self: Box<Self>) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>> {
        let committed = Arc::clone(&self.committed);
        let rolled_back = Arc::clone(&self.rolled_back);
        Box::pin(async move {
            if rolled_back.load(Ordering::SeqCst) {
                return Err(AppError::conflict(
                    "Cannot commit a transaction that has already rolled back",
                ));
            }
            if committed.swap(true, Ordering::SeqCst) {
                return Err(AppError::conflict("Transaction already committed"));
            }
            Ok(())
        })
    }

    fn rollback(self: Box<Self>) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>> {
        let committed = Arc::clone(&self.committed);
        let rolled_back = Arc::clone(&self.rolled_back);
        Box::pin(async move {
            if committed.load(Ordering::SeqCst) {
                return Err(AppError::conflict(
                    "Cannot roll back a transaction that has already committed",
                ));
            }
            if rolled_back.swap(true, Ordering::SeqCst) {
                return Err(AppError::conflict("Transaction already rolled back"));
            }
            Ok(())
        })
    }

    fn create_savepoint<'a>(
        &'a mut self,
        name: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send + 'a>> {
        let committed = Arc::clone(&self.committed);
        let rolled_back = Arc::clone(&self.rolled_back);
        let savepoints = Arc::clone(&self.savepoints);
        let name_owned = name.to_string();

        Box::pin(async move {
            if committed.load(Ordering::SeqCst) || rolled_back.load(Ordering::SeqCst) {
                return Err(AppError::conflict(
                    "Cannot create a savepoint on a finalized transaction",
                ));
            }
            let mut lock = savepoints.lock().await;
            if lock.contains(&name_owned) {
                return Err(AppError::conflict(format!(
                    "Savepoint '{name_owned}' already exists in transaction"
                )));
            }
            lock.push(name_owned);
            Ok(())
        })
    }

    fn rollback_to_savepoint<'a>(
        &'a mut self,
        name: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send + 'a>> {
        let committed = Arc::clone(&self.committed);
        let rolled_back = Arc::clone(&self.rolled_back);
        let savepoints = Arc::clone(&self.savepoints);
        let name_owned = name.to_string();

        Box::pin(async move {
            if committed.load(Ordering::SeqCst) || rolled_back.load(Ordering::SeqCst) {
                return Err(AppError::conflict(
                    "Cannot rollback to a savepoint on a finalized transaction",
                ));
            }
            let mut lock = savepoints.lock().await;
            if let Some(pos) = lock.iter().position(|s| s == &name_owned) {
                lock.truncate(pos + 1);
                Ok(())
            } else {
                Err(AppError::not_found(format!(
                    "Savepoint '{name_owned}' not found in active transaction"
                )))
            }
        })
    }

    fn release_savepoint<'a>(
        &'a mut self,
        name: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send + 'a>> {
        let committed = Arc::clone(&self.committed);
        let rolled_back = Arc::clone(&self.rolled_back);
        let savepoints = Arc::clone(&self.savepoints);
        let name_owned = name.to_string();

        Box::pin(async move {
            if committed.load(Ordering::SeqCst) || rolled_back.load(Ordering::SeqCst) {
                return Err(AppError::conflict(
                    "Cannot release a savepoint on a finalized transaction",
                ));
            }
            let mut lock = savepoints.lock().await;
            if let Some(pos) = lock.iter().position(|s| s == &name_owned) {
                lock.remove(pos);
                Ok(())
            } else {
                Err(AppError::not_found(format!(
                    "Savepoint '{name_owned}' not found in active transaction"
                )))
            }
        })
    }
}

#[cfg(feature = "postgres")]
pub struct PostgresTransaction {
    tx: Option<sqlx::Transaction<'static, sqlx::Postgres>>,
}

#[cfg(feature = "postgres")]
impl PostgresTransaction {
    pub fn new(tx: sqlx::Transaction<'static, sqlx::Postgres>) -> Self {
        Self { tx: Some(tx) }
    }
}

#[cfg(feature = "postgres")]
impl Transaction for PostgresTransaction {
    fn commit(mut self: Box<Self>) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>> {
        Box::pin(async move {
            if let Some(tx) = self.tx.take() {
                tx.commit()
                    .await
                    .map_err(|e| AppError::persistence(format!("Postgres commit failed: {e}")))?;
                Ok(())
            } else {
                Err(AppError::conflict("Transaction already finalized"))
            }
        })
    }

    fn rollback(mut self: Box<Self>) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>> {
        Box::pin(async move {
            if let Some(tx) = self.tx.take() {
                tx.rollback()
                    .await
                    .map_err(|e| AppError::persistence(format!("Postgres rollback failed: {e}")))?;
                Ok(())
            } else {
                Err(AppError::conflict("Transaction already finalized"))
            }
        })
    }
}
