//! Generic repository abstractions.

use kernel::error::AppError;
use kernel::identity::TenantId;
use std::future::Future;
use std::pin::Pin;

pub trait Repository<T, ID>: Send + Sync {
    fn find_by_id(
        &self,
        tenant_id: TenantId,
        id: ID,
    ) -> Pin<Box<dyn Future<Output = Result<Option<T>, AppError>> + Send>>;

    fn save(
        &self,
        tenant_id: TenantId,
        entity: T,
    ) -> Pin<Box<dyn Future<Output = Result<T, AppError>> + Send>>;

    fn delete(
        &self,
        tenant_id: TenantId,
        id: ID,
    ) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>>;
}
