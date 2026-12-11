//! Context-bound MySQL tenant data-plane handles (KF10.09).
//!
//! A tenant pool is a capability, not a raw `MySqlPool` lookup. The registry
//! mints this handle only after validating a host-attested `ExecutionContext`
//! and the durable control-plane lifecycle/binding state. The handle exposes
//! tenant-bound store adapters; it never exposes the underlying pool.
//!
//! `MySqlModelStore` and `MySqlReadModelStore` remain low-level driver
//! implementations. The demo host wraps its shared control-plane pool in
//! platform-only adapters; application tenant requests must use bound
//! variants created from this handle.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use eghil_context::ExecutionContext;
use eghil_foundation::{AppError, TenantId};
use eghil_models::{
    AggregateOp, FieldFilter, ListOpts, ModelDef, ModelStore, RawQuery, ReadModelDef,
    ReadModelRefreshResult, ReadModelStaleness, ReadModelStore, Record,
};
use serde_json::Value as Json;
use uuid::Uuid;

use super::modelstore::{MySqlModelStore, MySqlModelTransaction};
use super::readmodel::MySqlReadModelStore;
use super::MySqlPool;

/// A request-scoped capability to one tenant's dedicated MySQL schema.
///
/// Fields are private and the only production constructor is
/// `MySqlTenantPoolRegistry::pool_for_execution`, which requires a verified
/// host-attested tenant execution context.
#[derive(Clone)]
pub struct MySqlTenantPoolHandle {
    tenant_id: TenantId,
    execution: Arc<ExecutionContext>,
    pool: MySqlPool,
}

impl std::fmt::Debug for MySqlTenantPoolHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MySqlTenantPoolHandle")
            .field("tenant_id", &self.tenant_id)
            .field("pool", &"<dedicated tenant pool>")
            .finish()
    }
}

impl MySqlTenantPoolHandle {
    pub(super) fn from_verified_pool(
        execution: Arc<ExecutionContext>,
        tenant_id: TenantId,
        pool: MySqlPool,
    ) -> Self {
        Self {
            tenant_id,
            execution,
            pool,
        }
    }

    fn ensure_context_live(&self) -> Result<(), AppError> {
        self.execution.ensure_verified_tenant_is(self.tenant_id)
    }

    /// The tenant this capability is pinned to. It cannot be changed.
    pub fn tenant_id(&self) -> TenantId {
        self.tenant_id
    }

    /// Construct a model store that cannot read or write another tenant's
    /// logical rows, even if a caller supplies a different `tenant_id` to the
    /// generic ModelStore port.
    pub fn model_store(&self) -> MySqlTenantModelStore {
        MySqlTenantModelStore::new_bound(self.tenant_id, self.pool.clone(), self.execution.clone())
    }

    /// Construct a read-model store pinned to the same tenant. All-tenant
    /// refresh is deliberately unavailable through this capability.
    pub fn read_model_store(&self) -> MySqlTenantReadModelStore {
        MySqlTenantReadModelStore::new_bound(
            self.tenant_id,
            self.pool.clone(),
            self.execution.clone(),
        )
    }

    /// Start a transaction-bound ORM session on this tenant's schema. The
    /// tenant scope is attached by the handle and cannot be selected by the
    /// caller.
    pub async fn begin_model_transaction(&self) -> Result<MySqlTenantModelTransaction, AppError> {
        self.ensure_context_live()?;
        let inner = MySqlModelStore::new(self.pool.clone())
            .begin_transaction(Some(self.tenant_id))
            .await?;
        Ok(MySqlTenantModelTransaction {
            tenant_id: self.tenant_id,
            execution: self.execution.clone(),
            inner,
        })
    }
}

/// A `ModelStore` permanently bound to one verified tenant-pool capability.
/// It rejects unscoped models and checks every tenant argument and record
/// tenant key before delegating to the existing SQL implementation.
pub struct MySqlTenantModelStore {
    tenant_id: TenantId,
    execution: Arc<ExecutionContext>,
    inner: MySqlModelStore,
}

impl std::fmt::Debug for MySqlTenantModelStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MySqlTenantModelStore")
            .field("tenant_id", &self.tenant_id)
            .finish_non_exhaustive()
    }
}

impl MySqlTenantModelStore {
    fn new_bound(tenant_id: TenantId, pool: MySqlPool, execution: Arc<ExecutionContext>) -> Self {
        Self {
            tenant_id,
            execution,
            inner: MySqlModelStore::new(pool),
        }
    }

    fn ensure_context_live(&self) -> Result<(), AppError> {
        self.execution.ensure_verified_tenant_is(self.tenant_id)
    }

    fn validate_model_scope(
        tenant_id: TenantId,
        model: &ModelDef,
        requested_tenant: Option<TenantId>,
    ) -> Result<(), AppError> {
        if !model.tenant_scoped {
            return Err(AppError::denied(
                "tenant-bound MySQL model store refuses a platform/unscoped model",
            ));
        }
        if requested_tenant != Some(tenant_id) {
            return Err(AppError::denied(
                "model tenant scope does not match the verified tenant-pool capability",
            ));
        }
        Ok(())
    }

    fn record_tenant(record: &Record) -> Option<TenantId> {
        let mut tenant_keys = record
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case("tenant_id"));
        let (key, value) = tenant_keys.next()?;
        // Require one canonical spelling. MySQL column identifiers are
        // case-insensitive, so `Tenant_ID` must not bypass the scope check.
        if key.as_str() != "tenant_id" || tenant_keys.next().is_some() {
            return None;
        }
        value
            .as_str()
            .and_then(|value| Uuid::parse_str(value).ok())
            .map(TenantId::from_uuid)
    }

    fn validate_record_tenant(
        tenant_id: TenantId,
        model: &ModelDef,
        record: &Record,
    ) -> Result<(), AppError> {
        if !model.tenant_scoped {
            return Err(AppError::denied(
                "tenant-bound MySQL model store refuses a platform/unscoped model",
            ));
        }
        if Self::record_tenant(record) != Some(tenant_id) {
            return Err(AppError::denied(
                "record tenant_id does not match the verified tenant-pool capability",
            ));
        }
        Ok(())
    }

    fn validate_change_tenant(
        _tenant_id: TenantId,
        model: &ModelDef,
        changes: &Record,
    ) -> Result<(), AppError> {
        if !model.tenant_scoped {
            return Err(AppError::denied(
                "tenant-bound MySQL model store refuses a platform/unscoped model",
            ));
        }
        if changes
            .keys()
            .any(|key| key.eq_ignore_ascii_case("tenant_id"))
        {
            return Err(AppError::denied(
                "tenant_id is immutable through a tenant-bound model store, regardless of identifier casing",
            ));
        }
        Ok(())
    }
}

impl ModelStore for MySqlTenantModelStore {
    fn list(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
        opts: &ListOpts,
    ) -> Result<eghil_query::Page<Record>, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model, tenant)?;
        self.inner.list(model, Some(self.tenant_id), filters, opts)
    }

    fn find(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
        include_deleted: bool,
    ) -> Result<Option<Record>, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model, tenant)?;
        self.inner
            .find(model, id, Some(self.tenant_id), include_deleted)
    }

    fn insert(&self, model: &ModelDef, record: &Record) -> Result<Record, AppError> {
        self.ensure_context_live()?;
        Self::validate_record_tenant(self.tenant_id, model, record)?;
        self.inner.insert(model, record)
    }

    fn update(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
        changes: &Record,
    ) -> Result<Option<Record>, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model, tenant)?;
        Self::validate_change_tenant(self.tenant_id, model, changes)?;
        self.inner.update(model, id, Some(self.tenant_id), changes)
    }

    fn delete(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
    ) -> Result<bool, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model, tenant)?;
        self.inner.delete(model, id, Some(self.tenant_id))
    }

    fn query_raw(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        query: RawQuery,
    ) -> Result<Vec<Record>, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model, tenant)?;
        self.inner.query_raw(model, Some(self.tenant_id), query)
    }

    fn upsert(
        &self,
        model: &ModelDef,
        record: &Record,
        conflict: &[String],
    ) -> Result<Record, AppError> {
        self.ensure_context_live()?;
        Self::validate_record_tenant(self.tenant_id, model, record)?;
        self.inner.upsert(model, record, conflict)
    }

    fn aggregate(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
        op: AggregateOp,
    ) -> Result<Json, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model, tenant)?;
        self.inner
            .aggregate(model, Some(self.tenant_id), filters, op)
    }

    fn exists(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
    ) -> Result<bool, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model, tenant)?;
        self.inner.exists(model, Some(self.tenant_id), filters)
    }

    fn find_by(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
        include_deleted: bool,
    ) -> Result<Option<Record>, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model, tenant)?;
        self.inner
            .find_by(model, Some(self.tenant_id), filters, include_deleted)
    }

    fn find_for_update(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
        include_deleted: bool,
    ) -> Result<Option<Record>, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model, tenant)?;
        self.inner
            .find_for_update(model, id, Some(self.tenant_id), include_deleted)
    }

    fn insert_or_ignore(
        &self,
        model: &ModelDef,
        record: &Record,
    ) -> Result<Option<Record>, AppError> {
        self.ensure_context_live()?;
        Self::validate_record_tenant(self.tenant_id, model, record)?;
        self.inner.insert_or_ignore(model, record)
    }

    fn update_filtered(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
        changes: &Record,
    ) -> Result<Vec<Record>, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model, tenant)?;
        Self::validate_change_tenant(self.tenant_id, model, changes)?;
        self.inner
            .update_filtered(model, Some(self.tenant_id), filters, changes)
    }

    fn delete_filtered(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
    ) -> Result<Vec<Record>, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model, tenant)?;
        self.inner
            .delete_filtered(model, Some(self.tenant_id), filters)
    }

    fn force_delete(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
    ) -> Result<bool, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model, tenant)?;
        self.inner.force_delete(model, id, Some(self.tenant_id))
    }

    fn truncate(&self, _model: &ModelDef, _env: &str) -> Result<(), AppError> {
        Err(AppError::denied(
            "tenant-bound MySQL model store does not expose table-wide TRUNCATE",
        ))
    }

    fn increment(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
        field: &str,
        by: i64,
        extra: &Record,
    ) -> Result<Option<Record>, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model, tenant)?;
        Self::validate_change_tenant(self.tenant_id, model, extra)?;
        if field.eq_ignore_ascii_case("tenant_id") {
            return Err(AppError::denied(
                "tenant_id is immutable and cannot be incremented, regardless of identifier casing",
            ));
        }
        self.inner
            .increment(model, id, Some(self.tenant_id), field, by, extra)
    }

    fn restore(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
    ) -> Result<Option<Record>, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model, tenant)?;
        self.inner.restore(model, id, Some(self.tenant_id))
    }
}

/// A transaction session permanently bound to the tenant that minted it.
/// The low-level transaction type is intentionally not exposed because its
/// generic compatibility methods also support platform models.
pub struct MySqlTenantModelTransaction {
    tenant_id: TenantId,
    execution: Arc<ExecutionContext>,
    inner: MySqlModelTransaction,
}

impl std::fmt::Debug for MySqlTenantModelTransaction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MySqlTenantModelTransaction")
            .field("tenant_id", &self.tenant_id)
            .finish_non_exhaustive()
    }
}

impl MySqlTenantModelTransaction {
    fn ensure_context_live(&self) -> Result<(), AppError> {
        self.execution.ensure_verified_tenant_is(self.tenant_id)
    }

    fn validate_model_scope(tenant_id: TenantId, model: &ModelDef) -> Result<(), AppError> {
        MySqlTenantModelStore::validate_model_scope(tenant_id, model, Some(tenant_id))
    }

    pub async fn find_for_update(
        &mut self,
        model: &ModelDef,
        id: Uuid,
        include_deleted: bool,
    ) -> Result<Option<Record>, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model)?;
        self.inner
            .find_for_update(model, id, Some(self.tenant_id), include_deleted)
            .await
    }

    pub async fn update_locked(
        &mut self,
        model: &ModelDef,
        id: Uuid,
        expected_version: Option<i64>,
        changes: &Record,
    ) -> Result<Option<Record>, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model)?;
        self.ensure_context_live()?;
        MySqlTenantModelStore::validate_change_tenant(self.tenant_id, model, changes)?;
        self.inner
            .update_locked(model, id, Some(self.tenant_id), expected_version, changes)
            .await
    }

    pub async fn insert(&mut self, model: &ModelDef, record: &Record) -> Result<Record, AppError> {
        self.ensure_context_live()?;
        MySqlTenantModelStore::validate_record_tenant(self.tenant_id, model, record)?;
        self.inner.insert(model, record).await
    }

    pub async fn delete_locked(&mut self, model: &ModelDef, id: Uuid) -> Result<bool, AppError> {
        self.ensure_context_live()?;
        Self::validate_model_scope(self.tenant_id, model)?;
        self.inner
            .delete_locked(model, id, Some(self.tenant_id))
            .await
    }

    pub async fn commit(self) -> Result<(), AppError> {
        self.ensure_context_live()?;
        self.inner.commit().await
    }

    /// Rollback remains available after context expiry so a stale request can
    /// always release its transactional resources without committing effects.
    pub async fn rollback(self) -> Result<(), AppError> {
        self.inner.rollback().await
    }
}

/// A materialised read-model store permanently bound to one tenant.
#[derive(Clone)]
pub struct MySqlTenantReadModelStore {
    tenant_id: TenantId,
    execution: Arc<ExecutionContext>,
    inner: MySqlReadModelStore,
}

impl std::fmt::Debug for MySqlTenantReadModelStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MySqlTenantReadModelStore")
            .field("tenant_id", &self.tenant_id)
            .finish_non_exhaustive()
    }
}

impl MySqlTenantReadModelStore {
    fn new_bound(tenant_id: TenantId, pool: MySqlPool, execution: Arc<ExecutionContext>) -> Self {
        Self {
            tenant_id,
            execution,
            inner: MySqlReadModelStore::new(pool),
        }
    }

    fn ensure_context_live(&self) -> Result<(), AppError> {
        self.execution.ensure_verified_tenant_is(self.tenant_id)
    }

    fn validate_scope(
        tenant_id: TenantId,
        read_model: &ReadModelDef,
        requested_tenant: Option<TenantId>,
    ) -> Result<(), AppError> {
        if !read_model.tenant_scoped {
            return Err(AppError::denied(
                "tenant-bound MySQL read-model store refuses a platform/unscoped projection",
            ));
        }
        if requested_tenant != Some(tenant_id) {
            return Err(AppError::denied(
                "read-model tenant scope does not match the verified tenant-pool capability",
            ));
        }
        Ok(())
    }

    fn denied_all_tenant_refresh(
    ) -> Pin<Box<dyn Future<Output = Result<ReadModelRefreshResult, AppError>> + Send + 'static>>
    {
        Box::pin(async {
            Err(AppError::denied(
                "tenant-bound MySQL read-model store cannot refresh all tenants",
            ))
        })
    }
}

impl ReadModelStore for MySqlTenantReadModelStore {
    fn refresh(
        &self,
        read_model: &ReadModelDef,
        tenant: Option<TenantId>,
    ) -> Pin<Box<dyn Future<Output = Result<ReadModelRefreshResult, AppError>> + Send + '_>> {
        if let Err(error) = self
            .ensure_context_live()
            .and_then(|_| Self::validate_scope(self.tenant_id, read_model, tenant))
        {
            return Box::pin(async move { Err(error) });
        }
        let execution = self.execution.clone();
        let tenant_id = self.tenant_id;
        let refresh = self.inner.refresh(read_model, Some(tenant_id));
        Box::pin(async move {
            execution.ensure_verified_tenant_is(tenant_id)?;
            refresh.await
        })
    }

    fn refresh_all_tenants(
        &self,
        _read_model: &ReadModelDef,
    ) -> Pin<Box<dyn Future<Output = Result<ReadModelRefreshResult, AppError>> + Send + '_>> {
        Self::denied_all_tenant_refresh()
    }

    fn staleness(
        &self,
        read_model: &ReadModelDef,
        tenant: Option<TenantId>,
    ) -> Pin<Box<dyn Future<Output = Result<ReadModelStaleness, AppError>> + Send + '_>> {
        if let Err(error) = self
            .ensure_context_live()
            .and_then(|_| Self::validate_scope(self.tenant_id, read_model, tenant))
        {
            return Box::pin(async move { Err(error) });
        }
        let execution = self.execution.clone();
        let tenant_id = self.tenant_id;
        let staleness = self.inner.staleness(read_model, Some(tenant_id));
        Box::pin(async move {
            execution.ensure_verified_tenant_is(tenant_id)?;
            staleness.await
        })
    }

    fn query(
        &self,
        read_model: &ReadModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
        opts: &ListOpts,
    ) -> Pin<Box<dyn Future<Output = Result<eghil_query::Page<Record>, AppError>> + Send + '_>> {
        if let Err(error) = self
            .ensure_context_live()
            .and_then(|_| Self::validate_scope(self.tenant_id, read_model, tenant))
        {
            return Box::pin(async move { Err(error) });
        }
        let execution = self.execution.clone();
        let tenant_id = self.tenant_id;
        let query = self.inner.query(read_model, Some(tenant_id), filters, opts);
        Box::pin(async move {
            execution.ensure_verified_tenant_is(tenant_id)?;
            query.await
        })
    }

    fn find(
        &self,
        read_model: &ReadModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
    ) -> Pin<Box<dyn Future<Output = Result<Option<Record>, AppError>> + Send + '_>> {
        if let Err(error) = self
            .ensure_context_live()
            .and_then(|_| Self::validate_scope(self.tenant_id, read_model, tenant))
        {
            return Box::pin(async move { Err(error) });
        }
        let execution = self.execution.clone();
        let tenant_id = self.tenant_id;
        let find = self.inner.find(read_model, id, Some(tenant_id));
        Box::pin(async move {
            execution.ensure_verified_tenant_is(tenant_id)?;
            find.await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_foundation::{ExecutionProfileKind, PrincipalId};
    use serde_json::json;
    use time::OffsetDateTime;

    fn context_for(tenant_id: TenantId) -> Arc<ExecutionContext> {
        ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
            .principal(eghil_context::PrincipalContext {
                id: PrincipalId::new(),
                display: None,
            })
            .tenant(eghil_context::TenantContext {
                id: tenant_id,
                slug: "tenant-test".into(),
                plan: "standard".into(),
            })
            .build()
            .expect("builder context must be structurally valid")
    }

    /// A pool that is structurally valid but never dials or reaps.
    ///
    /// See `tenant_jobstore::tests::lazy_store`: sqlx spawns its idle reaper at
    /// construction, so a bare `connect_lazy` panics outside a Tokio context
    /// even though nothing here ever acquires a connection.
    fn store_for(tenant_id: TenantId) -> MySqlTenantModelStore {
        let pool = sqlx::mysql::MySqlPoolOptions::new()
            .min_connections(0)
            .max_lifetime(None)
            .idle_timeout(None)
            .connect_lazy("mysql://nobody@127.0.0.1:3306/tenant_test")
            .expect("lazy pool must not dial");
        MySqlTenantModelStore::new_bound(tenant_id, pool, context_for(tenant_id))
    }

    #[test]
    fn model_store_rejects_missing_or_mismatched_tenant_scope_before_sql() {
        let tenant = TenantId::new();
        let other = TenantId::new();
        let store = store_for(tenant);
        let model = ModelDef::new("Appointment", "appointments").tenant_scoped();
        assert!(MySqlTenantModelStore::validate_model_scope(tenant, &model, Some(tenant)).is_ok());
        assert!(MySqlTenantModelStore::validate_model_scope(tenant, &model, None).is_err());
        assert!(MySqlTenantModelStore::validate_model_scope(tenant, &model, Some(other)).is_err());
    }

    #[test]
    fn tenant_model_store_denies_unscoped_queries_and_identity_mutations_before_sql() {
        let tenant = TenantId::new();
        let store = store_for(tenant);
        let platform_model = ModelDef::new("Principal", "principals");
        assert!(store
            .find(&platform_model, Uuid::new_v4(), Some(tenant), false)
            .is_err());

        let tenant_model = ModelDef::new("Appointment", "appointments").tenant_scoped();
        assert!(store
            .increment(
                &tenant_model,
                Uuid::new_v4(),
                Some(tenant),
                "tenant_id",
                1,
                &Record::new(),
            )
            .is_err());
        assert!(store.truncate(&tenant_model, "test").is_err());
    }

    #[test]
    fn model_store_rejects_platform_models_on_tenant_pool() {
        let tenant = TenantId::new();
        let store = store_for(tenant);
        let platform_model = ModelDef::new("Principal", "principals");
        assert!(
            MySqlTenantModelStore::validate_model_scope(tenant, &platform_model, Some(tenant))
                .is_err()
        );
    }

    #[test]
    fn tenant_transaction_rejects_platform_models_without_a_caller_scope_argument() {
        let tenant = TenantId::new();
        let tenant_model = ModelDef::new("Appointment", "appointments").tenant_scoped();
        let platform_model = ModelDef::new("Principal", "principals");
        assert!(MySqlTenantModelTransaction::validate_model_scope(tenant, &tenant_model).is_ok());
        assert!(
            MySqlTenantModelTransaction::validate_model_scope(tenant, &platform_model).is_err()
        );
    }

    #[test]
    fn tenant_id_is_immutable_in_increment_fields() {
        let tenant = TenantId::new();
        let model = ModelDef::new("Appointment", "appointments").tenant_scoped();
        assert!(MySqlTenantModelStore::validate_model_scope(tenant, &model, Some(tenant)).is_ok());
        assert!(
            MySqlTenantModelStore::validate_change_tenant(tenant, &model, &Record::new()).is_ok()
        );
        let mut change = Record::new();
        change.insert("tenant_id".into(), json!(tenant.to_string()));
        assert!(MySqlTenantModelStore::validate_change_tenant(tenant, &model, &change).is_err());
    }

    #[test]
    fn model_store_rejects_tenant_reassignment_in_records_and_changes() {
        let tenant = TenantId::new();
        let other = TenantId::new();
        let model = ModelDef::new("Appointment", "appointments").tenant_scoped();
        let mut record = Record::new();
        record.insert("tenant_id".into(), json!(other.to_string()));
        assert!(MySqlTenantModelStore::validate_record_tenant(tenant, &model, &record).is_err());
        assert!(MySqlTenantModelStore::validate_change_tenant(tenant, &model, &record).is_err());

        record.insert("tenant_id".into(), json!(tenant.to_string()));
        assert!(MySqlTenantModelStore::validate_record_tenant(tenant, &model, &record).is_ok());
        assert!(MySqlTenantModelStore::validate_change_tenant(tenant, &model, &record).is_err());
    }

    #[test]
    fn read_model_scope_rejects_cross_tenant_and_global_refresh() {
        let tenant = TenantId::new();
        let other = TenantId::new();
        let read_model = ReadModelDef::new("appointments_daily", "appointments_daily", "unused");
        assert!(
            MySqlTenantReadModelStore::validate_scope(tenant, &read_model, Some(tenant)).is_ok()
        );
        assert!(
            MySqlTenantReadModelStore::validate_scope(tenant, &read_model, Some(other)).is_err()
        );
        assert!(MySqlTenantReadModelStore::validate_scope(tenant, &read_model, None).is_err());
    }

    #[tokio::test]
    async fn read_model_store_rejects_all_tenant_refresh_without_sql() {
        let tenant = TenantId::new();
        let pool = MySqlPool::connect_lazy("mysql://nobody@127.0.0.1:3306/tenant_test")
            .expect("lazy pool must not dial");
        let store = MySqlTenantReadModelStore::new_bound(tenant, pool, context_for(tenant));
        let read_model = ReadModelDef::new("appointments_daily", "appointments_daily", "unused");
        assert!(store.refresh_all_tenants(&read_model).await.is_err());
    }
}
