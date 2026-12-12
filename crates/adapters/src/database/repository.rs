//! Repository implementations (in-memory and PostgreSQL).

use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::pin::Pin;
use std::sync::Arc;
use tokio::sync::RwLock;

use kernel::domain::Entity;
use kernel::error::AppError;
use kernel::identity::TenantId;
use platform_services::persistence::Repository;

/// In-memory repository for development and testing. Persists genuinely: the
/// caller supplies the key extractor (for `T: Entity`, pass `|e| e.id().clone()`).
pub struct InMemoryRepository<T, ID> {
    store: Arc<RwLock<HashMap<(TenantId, ID), T>>>,
    id_fn: Arc<dyn Fn(&T) -> ID + Send + Sync>,
}

impl<T, ID> InMemoryRepository<T, ID>
where
    T: Clone + Send + Sync + 'static,
    ID: Eq + Hash + Clone + Send + Sync + 'static,
{
    pub fn new(id_fn: impl Fn(&T) -> ID + Send + Sync + 'static) -> Self {
        Self {
            store: Arc::new(RwLock::new(HashMap::new())),
            id_fn: Arc::new(id_fn),
        }
    }
}

impl<T, ID> Repository<T, ID> for InMemoryRepository<T, ID>
where
    T: Clone + Send + Sync + 'static,
    ID: Eq + Hash + Clone + Send + Sync + 'static,
{
    fn find_by_id(
        &self,
        tenant_id: TenantId,
        id: ID,
    ) -> Pin<Box<dyn Future<Output = Result<Option<T>, AppError>> + Send>> {
        let store = Arc::clone(&self.store);
        Box::pin(async move {
            let reader = store.read().await;
            Ok(reader.get(&(tenant_id, id)).cloned())
        })
    }

    fn save(
        &self,
        tenant_id: TenantId,
        entity: T,
    ) -> Pin<Box<dyn Future<Output = Result<T, AppError>> + Send>> {
        let store = Arc::clone(&self.store);
        let id_fn = Arc::clone(&self.id_fn);
        Box::pin(async move {
            let id = id_fn(&entity);
            let mut writer = store.write().await;
            writer.insert((tenant_id, id), entity.clone());
            Ok(entity)
        })
    }

    fn delete(
        &self,
        tenant_id: TenantId,
        id: ID,
    ) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>> {
        let store = Arc::clone(&self.store);
        Box::pin(async move {
            let mut writer = store.write().await;
            writer.remove(&(tenant_id, id));
            Ok(())
        })
    }
}

/// Tenant-and-id keyed store shape, named so the struct field and its accessors
/// do not each restate it.
type TenantScopedStore<T> = Arc<RwLock<HashMap<(TenantId, <T as Entity>::Id), T>>>;

/// In-memory repository for domain entities that automatically extracts identity.
pub struct EntityInMemoryRepository<T: Entity> {
    store: TenantScopedStore<T>,
}

impl<T> Default for EntityInMemoryRepository<T>
where
    T: Entity + Clone + 'static,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<T> EntityInMemoryRepository<T>
where
    T: Entity + Clone + 'static,
{
    pub fn new() -> Self {
        Self {
            store: Arc::new(RwLock::new(HashMap::new())),
        }
    }
}

impl<T> Repository<T, T::Id> for EntityInMemoryRepository<T>
where
    T: Entity + Clone + 'static,
{
    fn find_by_id(
        &self,
        tenant_id: TenantId,
        id: T::Id,
    ) -> Pin<Box<dyn Future<Output = Result<Option<T>, AppError>> + Send>> {
        let store = Arc::clone(&self.store);
        Box::pin(async move {
            let reader = store.read().await;
            Ok(reader.get(&(tenant_id, id)).cloned())
        })
    }

    fn save(
        &self,
        tenant_id: TenantId,
        entity: T,
    ) -> Pin<Box<dyn Future<Output = Result<T, AppError>> + Send>> {
        let store = Arc::clone(&self.store);
        Box::pin(async move {
            let id = entity.id().clone();
            let mut writer = store.write().await;
            writer.insert((tenant_id, id), entity.clone());
            Ok(entity)
        })
    }

    fn delete(
        &self,
        tenant_id: TenantId,
        id: T::Id,
    ) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>> {
        let store = Arc::clone(&self.store);
        Box::pin(async move {
            let mut writer = store.write().await;
            writer.remove(&(tenant_id, id));
            Ok(())
        })
    }
}

/// Key-extractable in-memory repository.
pub struct KeyedInMemoryRepository<T, ID> {
    store: Arc<RwLock<HashMap<(TenantId, ID), T>>>,
    id_fn: Arc<dyn Fn(&T) -> ID + Send + Sync>,
}

impl<T, ID> KeyedInMemoryRepository<T, ID>
where
    T: Clone + Send + Sync + 'static,
    ID: Eq + Hash + Clone + Send + Sync + 'static,
{
    pub fn new(id_fn: impl Fn(&T) -> ID + Send + Sync + 'static) -> Self {
        Self {
            store: Arc::new(RwLock::new(HashMap::new())),
            id_fn: Arc::new(id_fn),
        }
    }
}

impl<T, ID> Repository<T, ID> for KeyedInMemoryRepository<T, ID>
where
    T: Clone + Send + Sync + 'static,
    ID: Eq + Hash + Clone + Send + Sync + 'static,
{
    fn find_by_id(
        &self,
        tenant_id: TenantId,
        id: ID,
    ) -> Pin<Box<dyn Future<Output = Result<Option<T>, AppError>> + Send>> {
        let store = Arc::clone(&self.store);
        Box::pin(async move {
            let reader = store.read().await;
            Ok(reader.get(&(tenant_id, id)).cloned())
        })
    }

    fn save(
        &self,
        tenant_id: TenantId,
        entity: T,
    ) -> Pin<Box<dyn Future<Output = Result<T, AppError>> + Send>> {
        let store = Arc::clone(&self.store);
        let id_fn = Arc::clone(&self.id_fn);
        Box::pin(async move {
            let id = id_fn(&entity);
            let mut writer = store.write().await;
            writer.insert((tenant_id, id), entity.clone());
            Ok(entity)
        })
    }

    fn delete(
        &self,
        tenant_id: TenantId,
        id: ID,
    ) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>> {
        let store = Arc::clone(&self.store);
        Box::pin(async move {
            let mut writer = store.write().await;
            writer.remove(&(tenant_id, id));
            Ok(())
        })
    }
}

#[cfg(feature = "postgres")]
pub struct PostgresEntityRepository {
    pool: sqlx::PgPool,
    table_name: String,
}

#[cfg(feature = "postgres")]
impl PostgresEntityRepository {
    pub fn new(pool: sqlx::PgPool, table_name: impl Into<String>) -> Self {
        Self {
            pool,
            table_name: table_name.into(),
        }
    }

    pub fn pool(&self) -> &sqlx::PgPool {
        &self.pool
    }

    pub fn table_name(&self) -> &str {
        &self.table_name
    }
}
