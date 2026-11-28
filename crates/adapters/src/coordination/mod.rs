pub mod distributed_lock;
pub mod fencing;
pub mod leader_election;
#[cfg(feature = "redis")]
pub mod rate_limit;

pub use distributed_lock::{DistributedLock, InMemoryDistributedLock, LockLease};
#[cfg(feature = "redis")]
pub use distributed_lock::{RedisDistributedLock, RedisLockCapabilities};
pub use fencing::{
    CoordinationScope, FenceDecision, FencedLockCoordinator, FencedLockLease, FencingToken,
    FencingTokenAuthority,
};
pub use leader_election::{
    FencedLeaderCoordinator, InMemoryLeaderElection, LeaderElection, LeaderLease,
    LeaderObservation, LeadershipRole,
};
#[cfg(feature = "redis")]
pub use rate_limit::RedisRateLimitStore;
