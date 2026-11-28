//! Kelson infrastructure adapters: database, message broker,
//! object storage, telemetry, and external integrations.

pub mod cache;
pub mod coordination;
pub mod data;
pub mod database;
pub mod identity;
pub mod infra;

#[cfg(any(feature = "postgres", feature = "mysql"))]
pub mod job_intent;
pub mod messaging;
pub mod storage;

#[cfg(any(feature = "postgres", feature = "mysql"))]
pub mod workflow_job_bridge;

pub use cache::{CompositeCacheKey, SingleFlight};
#[cfg(any(feature = "mysql", feature = "postgres"))]
pub use cache::{VerifiedTenantCacheHandle, VerifiedTenantCacheResolver};
#[cfg(any(feature = "mysql", feature = "postgres"))]
pub use storage::{VerifiedTenantStorageHandle, VerifiedTenantStorageResolver};
pub use data::{
    DataAdapter, DataAdapterCapabilityProfile, DataFilter, DataQueryResult, DataQuerySpec,
    DataRecord, DataValue, FilterOp, GraphStoreDataAdapter, LakehouseEngineAdapter,
    ObjectStoreDataAdapter, PartitionManifest, PostgresDataAdapter, VectorStoreDataAdapter,
};
pub use identity::InMemoryMembershipAuthority;
#[cfg(feature = "identity")]
pub use identity::StoreMembershipAuthority;
pub use infra::{
    AwsCloudAdapter, BareMetalPrivateAdapter, InfrastructureAdapter, InfrastructureResourceSpec,
    KubernetesAdapter, LinuxEdgeAdapter, ObservedInfrastructureResource, ProvisioningReceipt,
};

#[cfg(feature = "redis")]
pub use coordination::{RedisDistributedLock, RedisLockCapabilities, RedisRateLimitStore};
pub use coordination::{
    DistributedLock, InMemoryDistributedLock, InMemoryLeaderElection, LeaderElection,
    LeadershipRole, LeaderLease, LeaderObservation, FencedLeaderCoordinator, LockLease, CoordinationScope, FenceDecision, FencedLockCoordinator, FencedLockLease, FencingToken, FencingTokenAuthority,
};
pub use database::{
    ConnectionPool, DialectId, EntityInMemoryRepository, InMemoryConnectionPool,
    InMemoryMigrationRunner, InMemoryRepository, InMemoryTransaction, JoinClause, JoinType,
    KeyedInMemoryRepository, MigrationRunner, MigrationScript, Model, OrderDirection,
    ParameterizedQuery, ParameterizedQueryBuilder, PoolConfig, QueryBuilder, SqlParam,
};
#[cfg(feature = "postgres")]
pub use database::{
    PostgresEntityRepository, PostgresMigrationRunner, PostgresTransaction, TenantGuardedPool,
};
pub use messaging::{ChannelId, InMemoryMessagePublisher, MessagePublisher, MessageSubscriber};
pub use storage::{BlobStore, InMemoryBlobStore, InMemoryMetadataStore, ManagedInMemoryBlobStore, MetadataStore};

#[cfg(feature = "postgres")]
pub use database::tenant_authority::PgTenantAuthorityServices;
#[cfg(feature = "mysql")]
pub use database::tenant_authority::MySqlTenantAuthorityServices;

#[cfg(feature = "postgres")]
pub use database::postgres::{PgFencingAuthority, PgRuntimeActivationAuthority, PgRuntimeServingAdmissionAuthority, PgRuntimeServingNodeLedger};
#[cfg(feature = "mysql")]
pub use database::mysql::{MySqlFencingAuthority, MySqlRuntimeActivationAuthority, MySqlRuntimeServingAdmissionAuthority, MySqlRuntimeServingNodeLedger};

#[cfg(feature = "postgres")]
pub use database::postgres::PgWorkflowStorage;
#[cfg(feature = "mysql")]
pub use database::mysql::MySqlWorkflowStorage;
pub use database::WorkflowAccessScope;
