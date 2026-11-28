pub mod fencing;
pub mod distributed_lock;
pub mod leader_election;
#[cfg(feature = "redis")]
pub mod rate_limit;

#[cfg(feature = "redis")]
pub use distributed_lock::{RedisDistributedLock, RedisLockCapabilities};
pub use distributed_lock::{DistributedLock, InMemoryDistributedLock, LockLease};
pub use fencing::{CoordinationScope, FenceDecision, FencedLockCoordinator, FencedLockLease, FencingToken, FencingTokenAuthority};
pub use leader_election::{InMemoryLeaderElection, LeaderElection, LeaderLease, LeaderObservation, LeadershipRole, FencedLeaderCoordinator};
#[cfg(feature = "redis")]
pub use rate_limit::RedisRateLimitStore;
