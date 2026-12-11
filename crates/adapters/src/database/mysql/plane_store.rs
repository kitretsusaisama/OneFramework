//! MySQL control-plane stores for the shared host database.
//!
//! The shared MySQL control-plane pool has no row-level security and must not
//! act as a tenant data store. These adapters are the only generic store ports
//! installed against that pool by the demo host: they accept platform models
//! only. Tenant-owned models/read-models must be resolved from a verified
//! `MySqlTenantPoolHandle` for each request.

use std::future::Future;
use std::pin::Pin;

use eghil_foundation::{AppError, TenantId};
use eghil_models::{
    AggregateOp, FieldFilter, ListOpts, ModelDef, ModelStore, RawQuery, ReadModelDef,
    ReadModelRefreshResult, ReadModelStaleness, ReadModelStore, Record,
};
use serde_json::Value as Json;
use uuid::Uuid;

use super::modelstore::MySqlModelStore;
use super::readmodel::MySqlReadModelStore;
use super::MySqlPool;

fn validate_platform_model(model: &ModelDef, tenant: Option<TenantId>) -> Result<(), AppError> {
    if model.tenant_scoped
        || tenant.is_some()
        || model
            .fields
            .iter()
            .any(|field| field.name.eq_ignore_ascii_case("tenant_id"))
    {
        return Err(AppError::denied(
            "shared MySQL control-plane store refuses tenant-scoped models or tenant identity fields",
        ));
    }
    Ok(())
}

fn validate_platform_record(model: &ModelDef, record: &Record) -> Result<(), AppError> {
    validate_platform_model(model, None)?;
    if record
        .keys()
        .any(|key| key.eq_ignore_ascii_case("tenant_id"))
    {
        return Err(AppError::denied(
            "shared MySQL control-plane store refuses tenant-bearing records",
        ));
    }
    Ok(())
}

fn validate_platform_changes(model: &ModelDef, changes: &Record) -> Result<(), AppError> {
    validate_platform_model(model, None)?;
    if changes
        .keys()
        .any(|key| key.eq_ignore_ascii_case("tenant_id"))
    {
        return Err(AppError::denied(
            "shared MySQL control-plane store refuses tenant identity mutation",
        ));
    }
    Ok(())
}

/// Generic `ModelStore` facade for the shared MySQL control-plane pool.
/// Tenant models cannot use this adapter, even with a caller-supplied tenant
/// ID. It intentionally does not implement a dynamic ID-to-pool lookup.
pub struct MySqlControlPlaneModelStore {
    inner: MySqlModelStore,
}

impl std::fmt::Debug for MySqlControlPlaneModelStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MySqlControlPlaneModelStore")
            .finish_non_exhaustive()
    }
}

impl MySqlControlPlaneModelStore {
    pub fn new(pool: MySqlPool) -> Self {
        Self {
            inner: MySqlModelStore::new(pool),
        }
    }

    pub fn with_read_pool(mut self, pool: MySqlPool) -> Self {
        self.inner = self.inner.with_read_pool(pool);
        self
    }
}

impl ModelStore for MySqlControlPlaneModelStore {
    fn list(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
        opts: &ListOpts,
    ) -> Result<eghil_query::Page<Record>, AppError> {
        validate_platform_model(model, tenant)?;
        self.inner.list(model, None, filters, opts)
    }

    fn find(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
        include_deleted: bool,
    ) -> Result<Option<Record>, AppError> {
        validate_platform_model(model, tenant)?;
        self.inner.find(model, id, None, include_deleted)
    }

    fn insert(&self, model: &ModelDef, record: &Record) -> Result<Record, AppError> {
        validate_platform_record(model, record)?;
        self.inner.insert(model, record)
    }

    fn update(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
        changes: &Record,
    ) -> Result<Option<Record>, AppError> {
        validate_platform_model(model, tenant)?;
        validate_platform_changes(model, changes)?;
        self.inner.update(model, id, None, changes)
    }

    fn delete(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
    ) -> Result<bool, AppError> {
        validate_platform_model(model, tenant)?;
        self.inner.delete(model, id, None)
    }

    fn query_raw(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        query: RawQuery,
    ) -> Result<Vec<Record>, AppError> {
        validate_platform_model(model, tenant)?;
        self.inner.query_raw(model, None, query)
    }

    fn upsert(
        &self,
        model: &ModelDef,
        record: &Record,
        conflict: &[String],
    ) -> Result<Record, AppError> {
        validate_platform_record(model, record)?;
        self.inner.upsert(model, record, conflict)
    }

    fn aggregate(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
        op: AggregateOp,
    ) -> Result<Json, AppError> {
        validate_platform_model(model, tenant)?;
        self.inner.aggregate(model, None, filters, op)
    }

    fn exists(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
    ) -> Result<bool, AppError> {
        validate_platform_model(model, tenant)?;
        self.inner.exists(model, None, filters)
    }

    fn find_by(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
        include_deleted: bool,
    ) -> Result<Option<Record>, AppError> {
        validate_platform_model(model, tenant)?;
        self.inner.find_by(model, None, filters, include_deleted)
    }

    fn find_for_update(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
        include_deleted: bool,
    ) -> Result<Option<Record>, AppError> {
        validate_platform_model(model, tenant)?;
        self.inner.find_for_update(model, id, None, include_deleted)
    }

    fn insert_or_ignore(
        &self,
        model: &ModelDef,
        record: &Record,
    ) -> Result<Option<Record>, AppError> {
        validate_platform_record(model, record)?;
        self.inner.insert_or_ignore(model, record)
    }

    fn update_filtered(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
        changes: &Record,
    ) -> Result<Vec<Record>, AppError> {
        validate_platform_model(model, tenant)?;
        validate_platform_changes(model, changes)?;
        self.inner.update_filtered(model, None, filters, changes)
    }

    fn delete_filtered(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
    ) -> Result<Vec<Record>, AppError> {
        validate_platform_model(model, tenant)?;
        self.inner.delete_filtered(model, None, filters)
    }

    fn force_delete(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
    ) -> Result<bool, AppError> {
        validate_platform_model(model, tenant)?;
        self.inner.force_delete(model, id, None)
    }

    fn truncate(&self, model: &ModelDef, env: &str) -> Result<(), AppError> {
        validate_platform_model(model, None)?;
        self.inner.truncate(model, env)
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
        validate_platform_model(model, tenant)?;
        validate_platform_changes(model, extra)?;
        if field.eq_ignore_ascii_case("tenant_id") {
            return Err(AppError::denied(
                "shared MySQL control-plane store refuses tenant identity increments",
            ));
        }
        self.inner.increment(model, id, None, field, by, extra)
    }

    fn restore(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
    ) -> Result<Option<Record>, AppError> {
        validate_platform_model(model, tenant)?;
        self.inner.restore(model, id, None)
    }
}

/// Read-model facade for the shared MySQL control-plane pool. It currently
/// refuses all projections because the only vetted MySQL projection is
/// tenant-owned. A platform-wide projection requires a separate reviewed
/// allowlist; changing `ReadModelDef::tenant_scoped` is not sufficient.
#[derive(Clone)]
pub struct MySqlControlPlaneReadModelStore {
    inner: MySqlReadModelStore,
}

impl std::fmt::Debug for MySqlControlPlaneReadModelStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MySqlControlPlaneReadModelStore")
            .finish_non_exhaustive()
    }
}

impl MySqlControlPlaneReadModelStore {
    pub fn new(pool: MySqlPool) -> Self {
        Self {
            inner: MySqlReadModelStore::new(pool),
        }
    }

    fn validate_scope(
        _read_model: &ReadModelDef,
        _tenant: Option<TenantId>,
    ) -> Result<(), AppError> {
        // MySqlReadModelStore's only checked-in vetted projection is
        // appointments_daily, which is tenant-owned. A caller-controlled
        // `tenant_scoped = false` flag cannot turn that query into a platform
        // projection. Keep the shared-pool adapter closed until a separately
        // reviewed platform-wide projection allowlist exists.
        Err(AppError::denied(
            "shared MySQL control-plane read-model store has no approved platform-wide projection",
        ))
    }
}

impl ReadModelStore for MySqlControlPlaneReadModelStore {
    fn refresh(
        &self,
        read_model: &ReadModelDef,
        tenant: Option<TenantId>,
    ) -> Pin<Box<dyn Future<Output = Result<ReadModelRefreshResult, AppError>> + Send + '_>> {
        if let Err(error) = Self::validate_scope(read_model, tenant) {
            return Box::pin(async move { Err(error) });
        }
        self.inner.refresh(read_model, None)
    }

    fn refresh_all_tenants(
        &self,
        read_model: &ReadModelDef,
    ) -> Pin<Box<dyn Future<Output = Result<ReadModelRefreshResult, AppError>> + Send + '_>> {
        if let Err(error) = Self::validate_scope(read_model, None) {
            return Box::pin(async move { Err(error) });
        }
        self.inner.refresh_all_tenants(read_model)
    }

    fn staleness(
        &self,
        read_model: &ReadModelDef,
        tenant: Option<TenantId>,
    ) -> Pin<Box<dyn Future<Output = Result<ReadModelStaleness, AppError>> + Send + '_>> {
        if let Err(error) = Self::validate_scope(read_model, tenant) {
            return Box::pin(async move { Err(error) });
        }
        self.inner.staleness(read_model, None)
    }

    fn query(
        &self,
        read_model: &ReadModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
        opts: &ListOpts,
    ) -> Pin<Box<dyn Future<Output = Result<eghil_query::Page<Record>, AppError>> + Send + '_>> {
        if let Err(error) = Self::validate_scope(read_model, tenant) {
            return Box::pin(async move { Err(error) });
        }
        self.inner.query(read_model, None, filters, opts)
    }

    fn find(
        &self,
        read_model: &ReadModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
    ) -> Pin<Box<dyn Future<Output = Result<Option<Record>, AppError>> + Send + '_>> {
        if let Err(error) = Self::validate_scope(read_model, tenant) {
            return Box::pin(async move { Err(error) });
        }
        self.inner.find(read_model, id, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pool that is structurally valid but never dials or reaps.
    ///
    /// `MySqlPool::connect_lazy` spawns sqlx's idle reaper immediately, which
    /// panics without a Tokio context. Nothing in this module ever acquires a
    /// connection — every assertion is a pre-SQL refusal — so the reaper is
    /// disabled rather than dragging an async runtime into synchronous tests.
    fn lazy_pool() -> MySqlPool {
        sqlx::mysql::MySqlPoolOptions::new()
            .min_connections(0)
            .max_lifetime(None)
            .idle_timeout(None)
            .connect_lazy("mysql://nobody@127.0.0.1:3306/control_test")
            .expect("lazy pool must not dial")
    }

    #[test]
    fn shared_control_store_rejects_tenant_models_and_tenant_ids_before_sql() {
        let store = MySqlControlPlaneModelStore::new(lazy_pool());
        let tenant = TenantId::new();
        let tenant_model = ModelDef::new("Appointment", "appointments").tenant_scoped();
        assert!(store
            .list(&tenant_model, Some(tenant), &[], &ListOpts::default())
            .is_err());
        assert!(store
            .list(&tenant_model, None, &[], &ListOpts::default())
            .is_err());

        let platform_model = ModelDef::new("Principal", "principals");
        assert!(validate_platform_model(&platform_model, None).is_ok());
        assert!(validate_platform_model(&platform_model, Some(tenant)).is_err());
    }

    #[test]
    fn shared_control_store_rejects_tenant_identity_fields_and_mutations() {
        let model = ModelDef::new("PlatformRecord", "platform_records");
        let mut record = Record::new();
        record.insert(
            "tenant_id".into(),
            serde_json::json!(TenantId::new().to_string()),
        );
        assert!(validate_platform_record(&model, &record).is_err());
        assert!(validate_platform_changes(&model, &record).is_err());
        let mut case_variant = Record::new();
        case_variant.insert(
            "Tenant_ID".into(),
            serde_json::json!(TenantId::new().to_string()),
        );
        assert!(validate_platform_record(&model, &case_variant).is_err());
        assert!(validate_platform_changes(&model, &case_variant).is_err());

        let tenant_column_model = ModelDef::new("Misdeclared", "appointments").field(
            eghil_models::FieldDef::new("tenant_id", eghil_models::FieldType::Uuid),
        );
        assert!(validate_platform_model(&tenant_column_model, None).is_err());
    }

    #[tokio::test]
    async fn shared_control_read_model_store_rejects_tenant_projection_before_sql() {
        let store = MySqlControlPlaneReadModelStore::new(lazy_pool());
        let tenant_model = ReadModelDef::new("appointments_daily", "appointments_daily", "unused");
        assert!(store.refresh(&tenant_model, None).await.is_err());
        assert!(store.refresh_all_tenants(&tenant_model).await.is_err());

        let mut falsely_platform = tenant_model.clone();
        falsely_platform.tenant_scoped = false;
        assert!(store.refresh(&falsely_platform, None).await.is_err());
        assert!(store.refresh_all_tenants(&falsely_platform).await.is_err());
    }
}
