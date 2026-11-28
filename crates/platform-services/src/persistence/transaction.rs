//! Transaction contracts, commits, rollbacks, and nested savepoints.

use kernel::error::AppError;
use std::future::Future;
use std::pin::Pin;

/// Represents an active database transaction.
pub trait Transaction: Send {
    /// Commits the transaction atomically.
    fn commit(self: Box<Self>) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>>;

    /// Rolls back the entire transaction.
    fn rollback(self: Box<Self>) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>>;

    /// Creates a named savepoint within the transaction.
    fn create_savepoint<'a>(
        &'a mut self,
        name: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send + 'a>> {
        let name_owned = name.to_string();
        Box::pin(async move {
            Err(AppError::not_implemented(format!(
                "Savepoints not supported for this transaction type (savepoint: {name_owned})"
            )))
        })
    }

    /// Rolls back changes made since the specified savepoint.
    fn rollback_to_savepoint<'a>(
        &'a mut self,
        name: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send + 'a>> {
        let name_owned = name.to_string();
        Box::pin(async move {
            Err(AppError::not_implemented(format!(
                "Savepoints not supported for this transaction type (rollback to: {name_owned})"
            )))
        })
    }

    /// Releases a named savepoint, keeping the changes in the current transaction.
    fn release_savepoint<'a>(
        &'a mut self,
        name: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send + 'a>> {
        let name_owned = name.to_string();
        Box::pin(async move {
            Err(AppError::not_implemented(format!(
                "Savepoints not supported for this transaction type (release: {name_owned})"
            )))
        })
    }
}
