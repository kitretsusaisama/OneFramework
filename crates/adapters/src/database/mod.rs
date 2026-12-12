pub mod capabilities;
pub mod connection_pool;
pub mod events;
pub mod migration_runner;
pub mod model;
// Only the driver backends consume the access-scope helpers; declaring them
// unconditionally compiled four dead items into every non-driver build.
#[cfg(any(feature = "postgres", feature = "mysql"))]
pub mod outbox_scope;
#[cfg(any(feature = "postgres", feature = "mysql"))]
pub(crate) mod pair_manifest;
#[cfg(any(feature = "postgres", feature = "mysql"))]
pub use outbox_scope::OutboxAccessScope;
#[cfg(feature = "mysql")]
pub mod mysql;
#[cfg(feature = "postgres")]
pub mod postgres;
pub mod query_builder;
#[cfg(any(feature = "postgres", feature = "mysql"))]
pub(crate) mod recovery_commit;
pub mod repository;
pub mod resource_manager;
#[cfg(any(feature = "postgres", feature = "mysql"))]
pub mod tenant_authority;
pub mod tenant_lifecycle;
pub mod transaction;
#[cfg(any(feature = "postgres", feature = "mysql"))]
pub mod workflow_scope;
#[cfg(any(feature = "postgres", feature = "mysql"))]
pub use workflow_scope::WorkflowAccessScope;

// ADR 0050 §2 is the contract `TenantGuardedPool` claims: a bound-parameter
// `set_config`, the GUC verified before commit, and `DISCARD ALL` on release.
// `postgres::TenantGuardedPool` implements all three; `connection_pool` carried a
// second type of the same name that interpolated the tenant into `SET LOCAL`,
// never checked it landed, and never reset the session — and it was THIS one that
// `database::TenantGuardedPool` published, so every generated application copied
// the non-conformant half. The inferior duplicate is gone rather than reconciled,
// per the one-implementation-per-port rule ADR 0048 §2 already applies.
pub use capabilities::{DriverCapabilities, EngineKind, ServerVersion};
pub use connection_pool::{ConnectionPool, InMemoryConnectionPool, PoolConfig};
pub use events::{redact_sql, DbEvent, DbEventBus, DbEventKind, DbEventListener, ListenerGuard};
#[cfg(feature = "postgres")]
pub use migration_runner::PostgresMigrationRunner;
pub use migration_runner::{InMemoryMigrationRunner, MigrationRunner, MigrationScript};
pub use model::{
    DialectId, JoinClause, JoinType, Model, OrderDirection, ParameterizedQuery,
    ParameterizedQueryBuilder, SqlParam,
};
#[cfg(feature = "postgres")]
pub use postgres::TenantGuardedPool;
pub use query_builder::QueryBuilder;
#[cfg(feature = "postgres")]
pub use repository::PostgresEntityRepository;
pub use repository::{EntityInMemoryRepository, InMemoryRepository, KeyedInMemoryRepository};
pub use resource_manager::{ManagedResource, ResourceManager};
pub use transaction::InMemoryTransaction;
#[cfg(feature = "postgres")]
pub use transaction::PostgresTransaction;
