//! Tenant-dedicated MySQL pool routing (KF10.05).
//!
//! MySQL has no PostgreSQL-style row-level security. This registry therefore
//! accepts only a connection authenticated as the deterministic tenant
//! principal and whose default database is the deterministic tenant schema.
//! The account must have no grants outside that schema. The control-plane
//! binding is provisioned separately by `database/provisioning/mysql_tenant_schema.sql`.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use eghil_context::ExecutionContext;
use eghil_contracts::{SecretProvider, SecretRef};
use eghil_foundation::{AppError, PrincipalId, TenantId};
use sha2::{Digest, Sha256};
use sqlx::{
    mysql::{MySql, MySqlConnectOptions, MySqlConnection, MySqlPoolOptions, MySqlSslMode},
    pool::PoolConnection,
    MySqlPool,
};
use std::str::FromStr;

// The tenant-binding rows are wide because the SELECTs join the binding
// table to the lifecycle record; named so the field list is not repeated.
type TenantBindingRow = (String, String, String, String, String, Option<String>, String, String);
type TenantMigrationBindingRow = (String, String, String, String, String, String, String, i64, String);

#[derive(Clone, Default)]
pub struct MySqlTenantPoolRegistry {
    pools: Arc<RwLock<HashMap<TenantId, TenantPoolBinding>>>,
}

#[derive(Clone)]
struct TenantPoolBinding {
    pool: MySqlPool,
    control_pool: MySqlPool,
    expected_account_host: String,
}

impl std::fmt::Debug for MySqlTenantPoolRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self.pools.read().map(|p| p.len()).unwrap_or_default();
        f.debug_struct("MySqlTenantPoolRegistry")
            .field("registered_tenants", &count)
            .finish()
    }
}

impl MySqlTenantPoolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Stable database and principal name derived from a non-system tenant ID.
    pub fn binding_names(tenant_id: TenantId) -> Result<(String, String), AppError> {
        if tenant_id.is_system() {
            return Err(AppError::denied(
                "system tenant cannot use the tenant application pool",
            ));
        }
        let uuid = tenant_id.to_string().replace('-', "").to_ascii_lowercase();
        if uuid.len() != 32 || !uuid.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(AppError::validation(
                "tenant id did not canonicalize to a UUID",
            ));
        }
        let name = format!("eghil_t_{uuid}");
        Ok((name.clone(), name))
    }

    /// Register a pool only after checking its effective authenticated account,
    /// default schema and grants. Duplicate tenant registrations are rejected;
    /// route replacement must be an explicit drain/rotation operation.
    async fn register(
        &self,
        control_pool: &MySqlPool,
        tenant_id: TenantId,
        pool: MySqlPool,
        expected_account_host: &str,
    ) -> Result<(), AppError> {
        validate_account_host(expected_account_host)?;
        let (expected_schema, expected_principal) = Self::binding_names(tenant_id)?;
        verify_connection_binding(
            &pool,
            &expected_schema,
            &expected_principal,
            expected_account_host,
        )
        .await?;
        verify_effective_grants(&pool, &expected_schema).await?;

        let mut pools = self
            .pools
            .write()
            .map_err(|_| AppError::persistence("MySQL tenant pool registry lock poisoned"))?;
        if pools.contains_key(&tenant_id) {
            return Err(AppError::conflict(
                "tenant pool already registered; drain and unregister before credential rotation",
            ));
        }
        pools.insert(
            tenant_id,
            TenantPoolBinding {
                pool,
                control_pool: control_pool.clone(),
                expected_account_host: expected_account_host.to_ascii_lowercase(),
            },
        );
        Ok(())
    }

    /// Resolve a previously provisioned, fully migrated tenant database binding
    /// from the central control database and enroll its dedicated application
    /// pool. The central database stores only a SecretProvider reference; the
    /// credential itself is fetched at runtime and never written to SQL/logs.
    ///
    /// This operation deliberately refuses `provisioning` bindings. A separate
    /// schema migration coordinator must finish migration fan-out and mark the
    /// binding `ready` with a non-empty schema version before it can serve work.
    pub async fn enroll_ready_binding_from_control_plane(
        &self,
        control_pool: &MySqlPool,
        tenant_id: TenantId,
        control_database_url: &str,
        migration_root: &std::path::Path,
        secrets: &dyn SecretProvider,
        max_connections: u32,
    ) -> Result<(), AppError> {
        if tenant_id.is_system() {
            return Err(AppError::denied(
                "system tenant cannot be enrolled in the tenant application pool registry",
            ));
        }
        if !(1..=16).contains(&max_connections) {
            return Err(AppError::validation(
                "tenant pool max_connections must be between 1 and 16",
            ));
        }
        let binding: Option<TenantBindingRow> = sqlx::query_as(
            "SELECT b.schema_name, b.principal_name, b.account_host, \
                 b.credential_secret_provider, b.credential_secret_name, b.schema_version, \
                 b.binding_state, l.state \
                 FROM tenant_db_bindings b \
                 JOIN tenant_lifecycle_records l ON l.tenant_id = b.tenant_id \
                 WHERE b.tenant_id = ?",
        )
        .bind(*tenant_id.as_uuid())
        .fetch_optional(control_pool)
        .await
        .map_err(|_| AppError::persistence("failed to read tenant database binding"))?;
        let (
            schema,
            principal,
            account_host,
            provider_id,
            secret_name,
            schema_version,
            state,
            lifecycle_state,
        ) = binding
            .ok_or_else(|| AppError::not_found("tenant database binding or lifecycle record"))?;
        let (expected_schema, expected_principal) = Self::binding_names(tenant_id)?;
        if schema != expected_schema || principal != expected_principal {
            return Err(AppError::denied(
                "tenant database binding does not match deterministic tenant identity",
            ));
        }
        validate_account_host(&account_host)?;
        if state != "ready"
            || lifecycle_state != "active"
            || schema_version.as_deref().unwrap_or_default().is_empty()
        {
            return Err(AppError::conflict(
                "tenant database binding is not ready or has no completed schema version",
            ));
        }
        if provider_id.is_empty() || secret_name.is_empty() {
            return Err(AppError::denied(
                "tenant database binding has no credential SecretProvider reference",
            ));
        }

        let secret_ref = SecretRef::new(provider_id, secret_name).with_tenant(tenant_id);
        let password = secrets.fetch(&secret_ref).map_err(AppError::from)?;
        if password.is_empty() {
            return Err(AppError::denied(
                "tenant database credential secret is empty",
            ));
        }
        let options = MySqlConnectOptions::from_str(control_database_url)
            .map_err(|_| {
                AppError::validation(
                    "control database URL cannot be used for tenant pool derivation",
                )
            })?
            .username(&principal)
            .password(password.expose())
            .database(&schema)
            .ssl_mode(MySqlSslMode::Required);

        // Pool callbacks enforce the authenticated principal/schema boundary
        // for both newly-created connections and connections returning from
        // the idle queue. The active lifecycle/binding check is performed
        // against the separate control-plane pool; no tenant credential can
        // query or mutate that control-plane state directly.
        let after_control_pool = control_pool.clone();
        let after_tenant_id = *tenant_id.as_uuid();
        let after_schema = expected_schema.clone();
        let after_principal = expected_principal.clone();
        let after_host = account_host.clone();
        let before_control_pool = control_pool.clone();
        let before_tenant_id = *tenant_id.as_uuid();
        let before_schema = expected_schema.clone();
        let before_principal = expected_principal.clone();
        let before_host = account_host.clone();
        let pool = MySqlPoolOptions::new()
            .max_connections(max_connections)
            .min_connections(1)
            .max_lifetime(super::POOL_MAX_LIFETIME)
            .idle_timeout(super::POOL_IDLE_TIMEOUT)
            .test_before_acquire(true)
            .acquire_timeout(std::time::Duration::from_secs(10))
            .after_connect(move |conn, _meta| {
                let control_pool = after_control_pool.clone();
                let schema = after_schema.clone();
                let principal = after_principal.clone();
                let host = after_host.clone();
                Box::pin(async move {
                    sqlx::query("SET time_zone = '+00:00'")
                        .execute(&mut *conn)
                        .await?;
                    sqlx::query("SET SESSION max_execution_time = 30000")
                        .execute(&mut *conn)
                        .await?;
                    sqlx::query("SET SESSION innodb_lock_wait_timeout = 30")
                        .execute(&mut *conn)
                        .await?;
                    sqlx::query("SET SESSION TRANSACTION ISOLATION LEVEL REPEATABLE READ")
                        .execute(&mut *conn)
                        .await?;
                    if !connection_identity_matches(conn, &schema, &principal, &host).await? {
                        return Err(sqlx::Error::Protocol(
                            "new MySQL tenant connection has the wrong account or schema".into(),
                        ));
                    }
                    if !connection_grants_are_tenant_scoped(conn, &schema).await? {
                        return Err(sqlx::Error::Protocol(
                            "new MySQL tenant connection has an out-of-schema or elevated grant"
                                .into(),
                        ));
                    }
                    if !tenant_binding_is_active(&control_pool, after_tenant_id).await? {
                        return Err(sqlx::Error::Protocol(
                            "tenant lifecycle or database binding is not active".into(),
                        ));
                    }
                    Ok(())
                })
            })
            .before_acquire(move |conn, _meta| {
                let control_pool = before_control_pool.clone();
                let schema = before_schema.clone();
                let principal = before_principal.clone();
                let host = before_host.clone();
                Box::pin(async move {
                    let identity_ok =
                        connection_identity_matches(conn, &schema, &principal, &host).await?;
                    if !identity_ok {
                        return Ok(false);
                    }
                    if !connection_grants_are_tenant_scoped(conn, &schema).await? {
                        return Ok(false);
                    }
                    tenant_binding_is_active(&control_pool, before_tenant_id).await
                })
            })
            .connect_with(options)
            .await
            .map_err(|_| AppError::persistence("failed to connect tenant database pool"))?;

        let schema_digest =
            super::tenant_migrations::assert_current(&pool, migration_root, tenant_id).await?;
        if schema_digest != schema_version.as_deref().unwrap_or_default() {
            return Err(AppError::conflict(
                "tenant schema does not match the recorded ready isolated migration digest",
            ));
        }
        self.register(control_pool, tenant_id, pool, &account_host)
            .await
    }

    /// Resolve a tenant-bound data-plane capability from verified execution
    /// authority. The returned handle does not expose a raw pool; it can only
    /// mint model/read-model stores pinned to this tenant. The underlying pool
    /// validates identity, effective grants and active lifecycle state in its
    /// connection callbacks as well as during this resolution.
    pub async fn pool_for_execution(
        &self,
        execution: Arc<ExecutionContext>,
    ) -> Result<super::tenant_store::MySqlTenantPoolHandle, AppError> {
        let tenant_id = execution.ensure_verified_tenant()?;
        let binding = {
            let pools = self
                .pools
                .read()
                .map_err(|_| AppError::persistence("MySQL tenant pool registry lock poisoned"))?;
            pools
                .get(&tenant_id)
                .cloned()
                .ok_or_else(|| AppError::not_found("tenant database pool"))?
        };
        ensure_binding_active(&binding.control_pool, tenant_id).await?;
        let (expected_schema, expected_principal) = Self::binding_names(tenant_id)?;
        verify_connection_binding(
            &binding.pool,
            &expected_schema,
            &expected_principal,
            &binding.expected_account_host,
        )
        .await?;
        verify_effective_grants(&binding.pool, &expected_schema).await?;
        // Re-check after all remote database checks. A request whose attestation
        // expired while resolution was in flight must not receive a capability.
        execution.ensure_verified_tenant_is(tenant_id)?;
        Ok(
            super::tenant_store::MySqlTenantPoolHandle::from_verified_pool(
                execution,
                tenant_id,
                binding.pool,
            ),
        )
    }

    /// Acquire a connection only from the authenticated execution tenant's
    /// pool, and re-check identity after pool checkout to detect configuration
    /// drift and accidental cross-tenant pool registration.
    pub async fn acquire_for_execution(
        &self,
        execution: &ExecutionContext,
    ) -> Result<PoolConnection<MySql>, AppError> {
        let tenant_id = execution.ensure_verified_tenant()?;
        let binding = {
            let pools = self
                .pools
                .read()
                .map_err(|_| AppError::persistence("MySQL tenant pool registry lock poisoned"))?;
            pools
                .get(&tenant_id)
                .cloned()
                .ok_or_else(|| AppError::not_found("tenant database pool"))?
        };
        ensure_binding_active(&binding.control_pool, tenant_id).await?;
        let (expected_schema, expected_principal) = Self::binding_names(tenant_id)?;
        let mut conn = binding
            .pool
            .acquire()
            .await
            .map_err(|e| AppError::persistence(format!("tenant pool acquire: {e}")))?;
        verify_connection_binding_on_connection(
            &mut conn,
            &expected_schema,
            &expected_principal,
            &binding.expected_account_host,
        )
        .await?;
        execution.ensure_verified_tenant_is(tenant_id)?;
        Ok(conn)
    }

    /// Whether a tenant currently has a routable application pool.
    pub fn is_registered(&self, tenant_id: TenantId) -> Result<bool, AppError> {
        self.pools
            .read()
            .map(|pools| pools.contains_key(&tenant_id))
            .map_err(|_| AppError::persistence("MySQL tenant pool registry lock poisoned"))
    }

    /// Remove routing only after a durable lifecycle transition has fenced new
    /// checkouts. `Pool::close` prevents acquisitions through cloned handles
    /// and waits for in-flight connections to return before schema DDL starts.
    pub async fn unregister_after_lifecycle_fence(
        &self,
        control_pool: &MySqlPool,
        tenant_id: TenantId,
    ) -> Result<bool, AppError> {
        let state: Option<String> =
            sqlx::query_scalar("SELECT state FROM tenant_lifecycle_records WHERE tenant_id = ?")
                .bind(*tenant_id.as_uuid())
                .fetch_optional(control_pool)
                .await
                .map_err(|_| {
                    AppError::persistence(
                        "failed to inspect tenant lifecycle before MySQL pool drain",
                    )
                })?;
        let state = state.ok_or_else(|| AppError::not_found("tenant lifecycle record"))?;
        if !matches!(
            state.as_str(),
            "migrating" | "suspended" | "quarantined" | "deleting" | "deleted" | "terminated"
        ) {
            return Err(AppError::conflict(
                "MySQL tenant pool drain requires a durable Migrating/Suspended/Quarantined/Deleting/Deleted/Terminated lifecycle state",
            ));
        }

        let binding = self
            .pools
            .write()
            .map_err(|_| AppError::persistence("MySQL tenant pool registry lock poisoned"))?
            .remove(&tenant_id);
        if let Some(binding) = binding {
            // This also waits for a request that cloned the pool just before
            // the lifecycle fence and registry removal.
            binding.pool.close().await;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub fn registered_tenant_count(&self) -> Result<usize, AppError> {
        self.pools
            .read()
            .map(|pools| pools.len())
            .map_err(|_| AppError::persistence("MySQL tenant pool registry lock poisoned"))
    }
}

/// Dedicated per-tenant schema migration coordinator. It uses a distinct
/// schema-scoped DDL principal, never the tenant application principal or the
/// platform control-plane credentials. A successful migration is followed by
/// one control-plane transaction that marks the binding ready and appends an
/// actor-attributed hash-linked receipt.
pub struct MySqlTenantSchemaCoordinator {
    control_pool: MySqlPool,
}

impl MySqlTenantSchemaCoordinator {
    pub fn new(control_pool: MySqlPool) -> Self {
        Self { control_pool }
    }

    /// Copy the authoritative tenant anchor into the isolated tenant schema.
    /// Child execution tables use this local row for referential integrity; the
    /// copy is accepted only when it exactly matches the control-plane record.
    async fn ensure_local_tenant_anchor(
        &self,
        tenant_schema_pool: &MySqlPool,
        tenant_id: TenantId,
    ) -> Result<(), AppError> {
        let authoritative: Option<(String, String, String, String)> =
            sqlx::query_as("SELECT slug, name, status, plan FROM tenants WHERE id = ?")
                .bind(*tenant_id.as_uuid())
                .fetch_optional(&self.control_pool)
                .await
                .map_err(|_| {
                    AppError::persistence(
                        "failed to read authoritative tenant anchor from control plane",
                    )
                })?;
        let (slug, name, status, plan) =
            authoritative.ok_or_else(|| AppError::not_found("control-plane tenant anchor"))?;

        let mut tx = tenant_schema_pool.begin().await.map_err(|_| {
            AppError::persistence("failed to begin local tenant anchor transaction")
        })?;
        sqlx::query(
            "INSERT IGNORE INTO tenants (id, slug, name, status, plan) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(*tenant_id.as_uuid())
        .bind(&slug)
        .bind(&name)
        .bind(&status)
        .bind(&plan)
        .execute(&mut *tx)
        .await
        .map_err(|_| AppError::persistence("failed to provision local tenant anchor"))?;

        let local: Option<(String, String, String, String)> =
            sqlx::query_as("SELECT slug, name, status, plan FROM tenants WHERE id = ? FOR UPDATE")
                .bind(*tenant_id.as_uuid())
                .fetch_optional(&mut *tx)
                .await
                .map_err(|_| AppError::persistence("failed to verify local tenant anchor"))?;
        if local.as_ref() != Some(&(slug, name, status, plan)) {
            return Err(AppError::conflict(
                "tenant-local anchor is absent or differs from authoritative control-plane metadata",
            ));
        }
        tx.commit()
            .await
            .map_err(|_| AppError::persistence("failed to commit local tenant anchor"))?;
        Ok(())
    }

    /// Migrate one tenant schema while its lifecycle is Provisioning (initial
    /// setup) or Migrating (a governed upgrade). DDL is applied under the
    /// dedicated migrator identity. On success, the central binding revision,
    /// ready-state and immutable audit receipt commit together.
    ///
    /// This method assumes the caller has already authenticated the platform
    /// operator and authorized `tenant.database.migrate`; the host façade owns
    /// that trust boundary and supplies the actor from its verified context.
    pub async fn migrate_and_mark_ready(
        &self,
        tenant_id: TenantId,
        actor: PrincipalId,
        operation_key: &str,
        control_database_url: &str,
        migration_root: &std::path::Path,
        secrets: &dyn SecretProvider,
    ) -> Result<String, AppError> {
        if tenant_id.is_system() || actor.is_anonymous() || actor == PrincipalId::system() {
            return Err(AppError::denied(
                "tenant schema migration requires a non-system tenant and authenticated platform actor",
            ));
        }
        if operation_key.is_empty()
            || operation_key.len() > 128
            || !operation_key.is_ascii()
            || !operation_key.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-')
            })
        {
            return Err(AppError::validation(
                "tenant schema migration operation key must be 1..128 ASCII identifier characters",
            ));
        }

        let binding: Option<TenantMigrationBindingRow> = sqlx::query_as(
            "SELECT b.schema_name, b.principal_name, b.account_host, \
             b.migration_principal_name, b.migration_secret_provider, b.migration_secret_name, \
             b.binding_state, b.binding_revision, l.state \
             FROM tenant_db_bindings b \
             JOIN tenant_lifecycle_records l ON l.tenant_id = b.tenant_id \
             WHERE b.tenant_id = ?",
        )
        .bind(*tenant_id.as_uuid())
        .fetch_optional(&self.control_pool)
        .await
        .map_err(|_| AppError::persistence("failed to read tenant schema migration binding"))?;
        let (
            schema,
            app_principal,
            account_host,
            migration_principal,
            secret_provider,
            secret_name,
            binding_state,
            binding_revision,
            lifecycle_state,
        ) = binding
            .ok_or_else(|| AppError::not_found("tenant database binding or lifecycle record"))?;

        let (expected_schema, expected_app_principal) =
            MySqlTenantPoolRegistry::binding_names(tenant_id)?;
        let expected_migration_principal = format!(
            "eghil_m_{}",
            tenant_id.to_string().replace('-', "").to_ascii_lowercase()
        );
        if schema != expected_schema
            || app_principal != expected_app_principal
            || migration_principal != expected_migration_principal
        {
            return Err(AppError::denied(
                "tenant schema migration binding does not match deterministic tenant identities",
            ));
        }
        validate_account_host(&account_host)?;

        // An already committed operation must be replayable even after the
        // tenant later becomes Active/Suspended/etc. The immutable receipt is
        // the result of that operation; do not reconnect with a DDL principal
        // or accidentally execute today's migration set on an idempotent retry.
        let prior_receipt: Option<(Vec<u8>, Vec<u8>, String)> = sqlx::query_as(
            "SELECT actor_principal_id, request_hash, schema_version \
             FROM tenant_db_binding_events WHERE tenant_id = ? AND operation_key = ?",
        )
        .bind(*tenant_id.as_uuid())
        .bind(operation_key)
        .fetch_optional(&self.control_pool)
        .await
        .map_err(|_| {
            AppError::persistence("failed to inspect prior tenant DB migration receipt")
        })?;
        if let Some((prior_actor, prior_hash, prior_version)) = prior_receipt {
            let expected_hash =
                tenant_binding_request_hash(tenant_id, actor, operation_key, &prior_version);
            if prior_actor.as_slice() != actor.as_uuid().as_bytes()
                || prior_hash.as_slice() != expected_hash.as_slice()
            {
                return Err(AppError::conflict(
                    "tenant database migration operation key was reused by another actor or with a different payload",
                ));
            }
            return Ok(prior_version);
        }

        let initial_setup = binding_state == "provisioning" && lifecycle_state == "provisioning";
        let governed_upgrade = binding_state == "ready" && lifecycle_state == "migrating";
        if !initial_setup && !governed_upgrade {
            return Err(AppError::conflict(
                "tenant schema migration requires a provisioning tenant or a lifecycle-governed migration state",
            ));
        }
        if secret_provider.is_empty() || secret_name.is_empty() {
            return Err(AppError::denied(
                "tenant binding has no DDL credential SecretProvider reference",
            ));
        }

        let secret_ref = SecretRef::new(secret_provider, secret_name).with_tenant(tenant_id);
        let password = secrets.fetch(&secret_ref).map_err(AppError::from)?;
        if password.is_empty() {
            return Err(AppError::denied(
                "tenant migration credential secret is empty",
            ));
        }
        let options = MySqlConnectOptions::from_str(control_database_url)
            .map_err(|_| AppError::validation("control database URL cannot be used for tenant migration connection derivation"))?
            .username(&migration_principal)
            .password(password.expose())
            .database(&schema)
            .ssl_mode(MySqlSslMode::Required);

        let migration_pool = MySqlPoolOptions::new()
            .max_connections(2)
            .min_connections(1)
            .max_lifetime(super::POOL_MAX_LIFETIME)
            .idle_timeout(super::POOL_IDLE_TIMEOUT)
            .test_before_acquire(true)
            .acquire_timeout(std::time::Duration::from_secs(15))
            .after_connect(|conn, _meta| {
                Box::pin(async move {
                    sqlx::query("SET time_zone = '+00:00'")
                        .execute(&mut *conn)
                        .await?;
                    sqlx::query("SET SESSION max_execution_time = 30000")
                        .execute(&mut *conn)
                        .await?;
                    sqlx::query("SET SESSION innodb_lock_wait_timeout = 30")
                        .execute(&mut *conn)
                        .await?;
                    sqlx::query("SET SESSION TRANSACTION ISOLATION LEVEL REPEATABLE READ")
                        .execute(&mut *conn)
                        .await?;
                    Ok(())
                })
            })
            .connect_with(options)
            .await
            .map_err(|_| AppError::persistence("failed to connect tenant schema migration pool"))?;

        verify_connection_binding(
            &migration_pool,
            &expected_schema,
            &expected_migration_principal,
            &account_host,
        )
        .await?;
        verify_effective_migration_grants(&migration_pool, &expected_schema).await?;

        // This is a closed tenant-only SQL shipment. Never invoke the
        // workspace/control-plane migration runner on a tenant schema.
        let migration_result = async {
            let digest = super::tenant_migrations::run_migrations(
                &migration_pool,
                migration_root,
                tenant_id,
            )
            .await?;
            self.ensure_local_tenant_anchor(&migration_pool, tenant_id).await?;
            let confirmed = super::tenant_migrations::assert_current(
                &migration_pool,
                migration_root,
                tenant_id,
            )
            .await?;
            if confirmed != digest || confirmed.len() != 64 {
                return Err(AppError::conflict(
                    "tenant schema migration did not converge to the approved isolated shipment digest",
                ));
            }
            Ok::<String, AppError>(confirmed)
        }
        .await;
        migration_pool.close().await;
        let schema_version = migration_result?;
        let request_hash =
            tenant_binding_request_hash(tenant_id, actor, operation_key, &schema_version);
        let mut tx = self.control_pool.begin().await.map_err(|_| {
            AppError::persistence("failed to begin tenant binding readiness transaction")
        })?;
        let locked: Option<(String, i64, String)> = sqlx::query_as(
            "SELECT b.binding_state, b.binding_revision, l.state \
             FROM tenant_db_bindings b \
             JOIN tenant_lifecycle_records l ON l.tenant_id = b.tenant_id \
             WHERE b.tenant_id = ? FOR UPDATE",
        )
        .bind(*tenant_id.as_uuid())
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| AppError::persistence("failed to lock tenant binding readiness state"))?;
        let (locked_binding_state, locked_revision, locked_lifecycle_state) = locked
            .ok_or_else(|| AppError::not_found("tenant database binding or lifecycle record"))?;

        let prior: Option<(Vec<u8>, String)> = sqlx::query_as(
            "SELECT request_hash, schema_version FROM tenant_db_binding_events \
             WHERE tenant_id = ? AND operation_key = ?",
        )
        .bind(*tenant_id.as_uuid())
        .bind(operation_key)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| {
            AppError::persistence("failed to inspect tenant binding idempotency receipt")
        })?;
        if let Some((prior_hash, prior_version)) = prior {
            if prior_hash.as_slice() != request_hash.as_slice() || prior_version != schema_version {
                return Err(AppError::conflict(
                    "tenant database migration operation key was reused with a different payload",
                ));
            }
            tx.commit().await.map_err(|_| {
                AppError::persistence("failed to close tenant binding idempotency replay")
            })?;
            return Ok(schema_version);
        }

        let state_still_valid = (locked_binding_state == "provisioning"
            && locked_lifecycle_state == "provisioning")
            || (locked_binding_state == "ready" && locked_lifecycle_state == "migrating");
        if !state_still_valid || locked_revision != binding_revision {
            return Err(AppError::conflict(
                "tenant lifecycle or database binding changed while schema migration was running",
            ));
        }
        let revision = binding_revision
            .checked_add(1)
            .ok_or_else(|| AppError::persistence("tenant DB binding revision exhausted"))?;
        let previous_head: Option<(i64, Vec<u8>)> = sqlx::query_as(
            "SELECT revision, event_hash FROM tenant_db_binding_events \
             WHERE tenant_id = ? ORDER BY revision DESC LIMIT 1 FOR UPDATE",
        )
        .bind(*tenant_id.as_uuid())
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| AppError::persistence("failed to read tenant DB binding event head"))?;
        let previous_hash = match (binding_revision, previous_head) {
            (0, None) => None,
            (expected_revision, Some((head_revision, hash)))
                if expected_revision > 0
                    && head_revision == expected_revision
                    && hash.len() == 32 =>
            {
                Some(hash)
            }
            _ => {
                return Err(AppError::persistence(
                    "tenant DB binding event chain does not match the binding revision",
                ));
            }
        };
        let previous_for_hash = previous_hash.as_deref().unwrap_or(&[]);
        let event_hash = tenant_binding_event_hash(
            previous_for_hash,
            tenant_id,
            revision,
            actor,
            operation_key,
            &schema_version,
            &request_hash,
        );
        let changed = sqlx::query(
            "UPDATE tenant_db_bindings \
             SET binding_state = 'ready', schema_version = ?, binding_revision = ?, updated_at = UTC_TIMESTAMP(6) \
             WHERE tenant_id = ? AND binding_revision = ?",
        )
        .bind(&schema_version)
        .bind(revision)
        .bind(*tenant_id.as_uuid())
        .bind(binding_revision)
        .execute(&mut *tx)
        .await
        .map_err(|_| AppError::persistence("failed to advance tenant DB binding readiness"))?;
        if changed.rows_affected() != 1 {
            return Err(AppError::conflict(
                "tenant DB binding revision changed during readiness commit",
            ));
        }
        let event_id = uuid::Uuid::now_v7();
        sqlx::query(
            "INSERT INTO tenant_db_binding_events \
             (tenant_id, revision, event_id, operation_key, actor_principal_id, action, schema_version, request_hash, previous_hash, event_hash, occurred_at) \
             VALUES (?, ?, ?, ?, ?, 'schema_migration_completed', ?, ?, ?, ?, UTC_TIMESTAMP(6))",
        )
        .bind(*tenant_id.as_uuid())
        .bind(revision)
        .bind(event_id)
        .bind(operation_key)
        .bind(*actor.as_uuid())
        .bind(&schema_version)
        .bind(request_hash.as_slice())
        .bind(previous_hash.as_deref())
        .bind(event_hash.as_slice())
        .execute(&mut *tx)
        .await
        .map_err(|_| AppError::persistence("failed to append tenant DB binding readiness receipt"))?;
        tx.commit()
            .await
            .map_err(|_| AppError::persistence("failed to commit tenant DB binding readiness"))?;
        Ok(schema_version)
    }
}

fn tenant_binding_request_hash(
    tenant_id: TenantId,
    actor: PrincipalId,
    operation_key: &str,
    schema_version: &str,
) -> [u8; 32] {
    let material = format!(
        "eghil-kf10-tenant-db-binding:v1\0{}\0{}\0{}\0{}",
        tenant_id, actor, operation_key, schema_version
    );
    Sha256::digest(material.as_bytes()).into()
}

fn tenant_binding_event_hash(
    previous_hash: &[u8],
    tenant_id: TenantId,
    revision: i64,
    actor: PrincipalId,
    operation_key: &str,
    schema_version: &str,
    request_hash: &[u8; 32],
) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(b"eghil-kf10-tenant-db-binding-event:v1\0");
    digest.update(previous_hash);
    digest.update(tenant_id.as_uuid().as_bytes());
    digest.update(revision.to_be_bytes());
    digest.update(actor.as_uuid().as_bytes());
    digest.update(operation_key.as_bytes());
    digest.update(schema_version.as_bytes());
    digest.update(request_hash);
    digest.finalize().into()
}

async fn verify_effective_migration_grants(
    pool: &MySqlPool,
    expected_schema: &str,
) -> Result<(), AppError> {
    let grants: Vec<String> = sqlx::query_scalar("SHOW GRANTS")
        .fetch_all(pool)
        .await
        .map_err(|_| AppError::persistence("MySQL tenant migration grant inspection failed"))?;
    if grants.is_empty() {
        return Err(AppError::denied(
            "tenant migration account returned no effective grants",
        ));
    }
    for grant in &grants {
        if !grant_is_migration_scoped(grant, expected_schema) {
            return Err(AppError::denied(format!(
                "MySQL tenant migration account has an out-of-schema or elevated grant: {}",
                redact_grant_identity(grant)
            )));
        }
    }
    Ok(())
}

fn grant_is_migration_scoped(grant: &str, expected_schema: &str) -> bool {
    let upper = grant.trim().to_ascii_uppercase();
    if upper.contains("WITH GRANT OPTION") {
        return false;
    }
    let Some((privileges, remainder)) = upper
        .strip_prefix("GRANT ")
        .and_then(|value| value.split_once(" ON "))
    else {
        return false;
    };
    let Some((target, _account)) = remainder.split_once(" TO ") else {
        return false;
    };
    let privilege_set: std::collections::BTreeSet<&str> =
        privileges.split(',').map(str::trim).collect();
    if target == "*.*" {
        return privilege_set.len() == 1 && privilege_set.contains("USAGE");
    }
    let expected_target = format!("`{}`.*", expected_schema.to_ascii_uppercase());
    if target != expected_target {
        return false;
    }
    let allowed: std::collections::BTreeSet<&str> = [
        "SELECT",
        "INSERT",
        "UPDATE",
        "DELETE",
        "CREATE",
        "ALTER",
        "DROP",
        "INDEX",
        "REFERENCES",
        "CREATE TEMPORARY TABLES",
        "LOCK TABLES",
        "CREATE VIEW",
        "SHOW VIEW",
        "TRIGGER",
        "EXECUTE",
    ]
    .into_iter()
    .collect();
    !privilege_set.is_empty()
        && privilege_set
            .iter()
            .all(|privilege| allowed.contains(privilege))
}

async fn ensure_binding_active(
    control_pool: &MySqlPool,
    tenant_id: TenantId,
) -> Result<(), AppError> {
    let state: Option<(String, String)> = sqlx::query_as(
        "SELECT b.binding_state, l.state \
         FROM tenant_db_bindings b \
         JOIN tenant_lifecycle_records l ON l.tenant_id = b.tenant_id \
         WHERE b.tenant_id = ?",
    )
    .bind(*tenant_id.as_uuid())
    .fetch_optional(control_pool)
    .await
    .map_err(|_| AppError::persistence("tenant database binding state could not be verified"))?;
    match state {
        Some((binding, lifecycle)) if binding == "ready" && lifecycle == "active" => Ok(()),
        Some(_) => Err(AppError::denied(
            "tenant database binding or lifecycle state does not permit execution",
        )),
        None => Err(AppError::not_found(
            "tenant database binding or lifecycle record",
        )),
    }
}

/// Callback-safe account/schema check. Returns false for an identity
/// mismatch so SQLx discards the connection rather than handing it to a
/// tenant request.
async fn connection_identity_matches(
    conn: &mut MySqlConnection,
    expected_schema: &str,
    expected_principal: &str,
    expected_account_host: &str,
) -> Result<bool, sqlx::Error> {
    let (schema, principal): (Option<String>, String) =
        sqlx::query_as("SELECT DATABASE(), CURRENT_USER()")
            .fetch_one(&mut *conn)
            .await?;
    let Some((matched_user, matched_host)) = principal.split_once('@') else {
        return Ok(false);
    };
    Ok(schema.as_deref() == Some(expected_schema)
        && matched_user == expected_principal
        && !matched_host.is_empty()
        && !matched_host.contains('%')
        && !matched_host.contains('_')
        && matched_host.eq_ignore_ascii_case(expected_account_host))
}

/// Inspect the effective grants on this very connection, not on a separate
/// pooled session, and accept only the tenant-schema DML allowlist plus the
/// unprivileged global USAGE grant.
async fn connection_grants_are_tenant_scoped(
    conn: &mut MySqlConnection,
    expected_schema: &str,
) -> Result<bool, sqlx::Error> {
    let grants: Vec<String> = sqlx::query_scalar("SHOW GRANTS")
        .fetch_all(&mut *conn)
        .await?;
    Ok(!grants.is_empty()
        && grants
            .iter()
            .all(|grant| grant_is_tenant_scoped(grant, expected_schema)))
}

/// Query the authoritative binding and lifecycle record from the control
/// plane. A missing, suspended, migrating or otherwise non-ready tenant cannot
/// receive a newly-created or reused connection.
async fn tenant_binding_is_active(
    control_pool: &MySqlPool,
    tenant_id: uuid::Uuid,
) -> Result<bool, sqlx::Error> {
    let state: Option<(String, String)> = sqlx::query_as(
        "SELECT b.binding_state, l.state \
         FROM tenant_db_bindings b \
         JOIN tenant_lifecycle_records l ON l.tenant_id = b.tenant_id \
         WHERE b.tenant_id = ?",
    )
    .bind(tenant_id)
    .fetch_optional(control_pool)
    .await?;
    Ok(matches!(state, Some((binding, lifecycle)) if binding == "ready" && lifecycle == "active"))
}

async fn verify_connection_binding(
    pool: &MySqlPool,
    expected_schema: &str,
    expected_principal: &str,
    expected_account_host: &str,
) -> Result<(), AppError> {
    let (schema, principal): (Option<String>, String) =
        sqlx::query_as("SELECT DATABASE(), CURRENT_USER()")
            .fetch_one(pool)
            .await
            .map_err(|e| AppError::persistence(format!("MySQL tenant identity probe: {e}")))?;
    verify_identity(
        schema.as_deref(),
        &principal,
        expected_schema,
        expected_principal,
        expected_account_host,
    )
}

async fn verify_connection_binding_on_connection(
    conn: &mut PoolConnection<MySql>,
    expected_schema: &str,
    expected_principal: &str,
    expected_account_host: &str,
) -> Result<(), AppError> {
    let (schema, principal): (Option<String>, String) =
        sqlx::query_as("SELECT DATABASE(), CURRENT_USER()")
            .fetch_one(&mut **conn)
            .await
            .map_err(|e| {
                AppError::persistence(format!("MySQL tenant checkout identity probe: {e}"))
            })?;
    verify_identity(
        schema.as_deref(),
        &principal,
        expected_schema,
        expected_principal,
        expected_account_host,
    )
}

fn verify_identity(
    schema: Option<&str>,
    principal: &str,
    expected_schema: &str,
    expected_principal: &str,
    expected_account_host: &str,
) -> Result<(), AppError> {
    let Some((matched_user, matched_host)) = principal.split_once('@') else {
        return Err(AppError::denied(
            "MySQL CURRENT_USER() returned an invalid account identity",
        ));
    };
    // CURRENT_USER() reports the account row actually selected by MySQL.
    // Retain and validate the host component: stripping it would allow a
    // wildcard-host account to masquerade as the intended tenant principal.
    if schema != Some(expected_schema)
        || matched_user != expected_principal
        || matched_host.is_empty()
        || matched_host.contains('%')
        || matched_host.contains('_')
        || !matched_host.eq_ignore_ascii_case(expected_account_host)
    {
        return Err(AppError::denied(
            "MySQL connection is not authenticated to the expected tenant schema and a non-wildcard tenant principal",
        ));
    }
    Ok(())
}

fn validate_account_host(host: &str) -> Result<(), AppError> {
    if host.is_empty()
        || host.len() > 255
        || !host.is_ascii()
        || host.contains('%')
        || host.contains('_')
        || !host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b':' | b'-'))
    {
        return Err(AppError::validation(
            "MySQL tenant account host must be a concrete DNS name or IP literal",
        ));
    }
    Ok(())
}

async fn verify_effective_grants(pool: &MySqlPool, expected_schema: &str) -> Result<(), AppError> {
    let grants: Vec<String> = sqlx::query_scalar("SHOW GRANTS")
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::persistence(format!("MySQL tenant grant inspection: {e}")))?;
    if grants.is_empty() {
        return Err(AppError::denied(
            "MySQL tenant account returned no effective grants",
        ));
    }
    for grant in &grants {
        if !grant_is_tenant_scoped(grant, expected_schema) {
            return Err(AppError::denied(format!(
                "MySQL tenant account has an out-of-schema or elevated grant: {}",
                redact_grant_identity(grant)
            )));
        }
    }
    Ok(())
}

fn grant_is_tenant_scoped(grant: &str, expected_schema: &str) -> bool {
    let upper = grant.trim().to_ascii_uppercase();
    if upper.contains("WITH GRANT OPTION") {
        return false;
    }

    let Some((privileges, remainder)) = upper
        .strip_prefix("GRANT ")
        .and_then(|value| value.split_once(" ON "))
    else {
        // Role grants and global administrative grants are never accepted.
        return false;
    };
    let Some((target, _account)) = remainder.split_once(" TO ") else {
        return false;
    };

    let privilege_set: std::collections::BTreeSet<&str> =
        privileges.split(',').map(str::trim).collect();
    if target == "*.*" {
        // MySQL represents a password-only account with a global USAGE grant.
        // It is safe only when it is the sole, unprivileged global grant.
        return privilege_set.len() == 1 && privilege_set.contains("USAGE");
    }

    let expected_target = format!("`{}`.*", expected_schema.to_ascii_uppercase());
    if target != expected_target {
        return false;
    }
    let allowed: std::collections::BTreeSet<&str> = [
        "SELECT",
        "INSERT",
        "UPDATE",
        "DELETE",
        "EXECUTE",
        "SHOW VIEW",
    ]
    .into_iter()
    .collect();
    !privilege_set.is_empty()
        && privilege_set
            .iter()
            .all(|privilege| allowed.contains(privilege))
}

fn redact_grant_identity(grant: &str) -> String {
    // Grant text includes the account name/host. It does not include passwords,
    // but keep logs low-sensitivity and bounded by omitting the TO identity.
    grant
        .split(" TO ")
        .next()
        .unwrap_or("unparseable grant")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_tenant_schema_and_principal_names() {
        let tenant = TenantId::new();
        let (schema, principal) = MySqlTenantPoolRegistry::binding_names(tenant).unwrap();
        assert_eq!(schema, principal);
        assert!(schema.starts_with("eghil_t_"));
        // eghil_t_ (8 chars) plus a 32-char hex tenant digest.
        assert_eq!(schema.len(), 40);
    }

    #[test]
    fn wildcard_or_cross_schema_grants_are_rejected() {
        assert!(grant_is_tenant_scoped(
            "GRANT USAGE ON *.* TO `u`@`h`",
            "eghil_t_a"
        ));
        assert!(grant_is_tenant_scoped(
            "GRANT SELECT, INSERT, UPDATE, DELETE, EXECUTE, SHOW VIEW ON `eghil_t_a`.* TO `u`@`h`",
            "eghil_t_a"
        ));
        assert!(!grant_is_tenant_scoped(
            "GRANT ALL PRIVILEGES ON `eghil_t_a`.* TO `u`@`h`",
            "eghil_t_a"
        ));
        assert!(!grant_is_tenant_scoped(
            "GRANT SELECT ON *.* TO `u`@`h`",
            "eghil_t_a"
        ));
        assert!(!grant_is_tenant_scoped(
            "GRANT SELECT ON `eghil_t_b`.* TO `u`@`h`",
            "eghil_t_a"
        ));
        assert!(!grant_is_tenant_scoped(
            "GRANT `admin`@`%` TO `u`@`h`",
            "eghil_t_a"
        ));
        assert!(!grant_is_tenant_scoped(
            "GRANT USAGE ON *.* TO `u`@`h` WITH GRANT OPTION",
            "eghil_t_a"
        ));
        assert!(!grant_is_tenant_scoped(
            "GRANT CREATE ON `eghil_t_a`.* TO `u`@`h`",
            "eghil_t_a"
        ));
    }

    #[test]
    fn migration_grants_are_schema_scoped_and_separate_from_runtime_grants() {
        assert!(grant_is_migration_scoped(
            "GRANT SELECT, INSERT, UPDATE, DELETE, CREATE, ALTER, DROP, INDEX, REFERENCES, CREATE TEMPORARY TABLES, LOCK TABLES, CREATE VIEW, SHOW VIEW, TRIGGER, EXECUTE ON `eghil_t_a`.* TO `eghil_m_a`@`10.0.0.12`",
            "eghil_t_a"
        ));
        assert!(grant_is_migration_scoped(
            "GRANT USAGE ON *.* TO `eghil_m_a`@`10.0.0.12`",
            "eghil_t_a"
        ));
        assert!(!grant_is_migration_scoped(
            "GRANT CREATE ON *.* TO `eghil_m_a`@`10.0.0.12`",
            "eghil_t_a"
        ));
        assert!(!grant_is_migration_scoped(
            "GRANT ALL PRIVILEGES ON `eghil_t_a`.* TO `eghil_m_a`@`10.0.0.12`",
            "eghil_t_a"
        ));
        assert!(!grant_is_migration_scoped(
            "GRANT CREATE ON `eghil_t_b`.* TO `eghil_m_a`@`10.0.0.12`",
            "eghil_t_a"
        ));
    }

    #[test]
    fn connection_identity_requires_both_schema_and_principal() {
        assert!(verify_identity(
            Some("eghil_t_a"),
            "eghil_t_a@10.0.0.12",
            "eghil_t_a",
            "eghil_t_a",
            "10.0.0.12"
        )
        .is_ok());
        assert!(verify_identity(
            Some("eghil_t_b"),
            "eghil_t_a@10.0.0.12",
            "eghil_t_a",
            "eghil_t_a",
            "10.0.0.12"
        )
        .is_err());
        assert!(verify_identity(
            Some("eghil_t_a"),
            "shared_app@10.0.0.12",
            "eghil_t_a",
            "eghil_t_a",
            "10.0.0.12"
        )
        .is_err());
        assert!(verify_identity(
            Some("eghil_t_a"),
            "eghil_t_a@%",
            "eghil_t_a",
            "eghil_t_a",
            "10.0.0.12"
        )
        .is_err());
        assert!(verify_identity(
            Some("eghil_t_a"),
            "eghil_t_a@10.0.0._",
            "eghil_t_a",
            "eghil_t_a",
            "10.0.0.12"
        )
        .is_err());
        assert!(verify_identity(
            Some("eghil_t_a"),
            "eghil_t_a@10.0.0.13",
            "eghil_t_a",
            "eghil_t_a",
            "10.0.0.12"
        )
        .is_err());
        assert!(validate_account_host("db.internal.example").is_ok());
        assert!(validate_account_host("10.0.0.12").is_ok());
        assert!(validate_account_host("%").is_err());
        assert!(validate_account_host("10.0.0._").is_err());
    }
}
