use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_LOCK_ID_BYTES: usize = 512;
const MAX_HOLDER_ID_BYTES: usize = 256;

/// A single acquisition of a distributed lock.
///
/// `holder_id` is diagnostic identity only. Authority is carried by the
/// private per-acquisition `lease_token` and the `fencing_token`. Reusing a
/// process/worker identity never reuses an acquisition identity.
#[derive(Clone, PartialEq, Eq)]
pub struct LockLease {
    pub lock_id: String,
    pub holder_id: String,
    pub ttl: Duration,
    /// Monotonic within the authority that issued this lease. A protected
    /// resource must compare this value against its last accepted fence.
    pub fencing_token: u64,
    lease_token: String,
}

impl std::fmt::Debug for LockLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LockLease")
            .field("lock_id", &self.lock_id)
            .field("holder_id", &self.holder_id)
            .field("ttl", &self.ttl)
            .field("fencing_token", &self.fencing_token)
            .field("lease_token", &"[REDACTED]")
            .finish()
    }
}

/// Compare-by-acquisition distributed lease operations.
///
/// A successful acquire returns a fresh lease identity. `release` and
/// `renew` must compare that identity, not merely `holder_id`; otherwise a
/// stale attempt from a reused worker identity can mutate its successor.
pub trait DistributedLock: Send + Sync {
    fn acquire(
        &self,
        lock_id: &str,
        holder_id: &str,
        ttl: Duration,
    ) -> impl std::future::Future<Output = Result<Option<LockLease>, String>> + Send;
    fn release(
        &self,
        lease: &LockLease,
    ) -> impl std::future::Future<Output = Result<bool, String>> + Send;
    fn renew(
        &self,
        lease: &LockLease,
    ) -> impl std::future::Future<Output = Result<bool, String>> + Send;
}

#[derive(Debug, Clone)]
struct HeldLease {
    holder_id: String,
    lease_token: String,
    fencing_token: u64,
    expires_at: Instant,
}

/// In-memory distributed-lock reference implementation for tests and local
/// development. It is process-local and MUST NOT be presented as a
/// cross-process coordination authority.
pub struct InMemoryDistributedLock {
    locks: Arc<Mutex<HashMap<String, HeldLease>>>,
    next_fencing_token: Arc<AtomicU64>,
}

impl Default for InMemoryDistributedLock {
    fn default() -> Self {
        Self::new()
    }
}

impl InMemoryDistributedLock {
    pub fn new() -> Self {
        Self {
            locks: Arc::new(Mutex::new(HashMap::new())),
            next_fencing_token: Arc::new(AtomicU64::new(1)),
        }
    }

    fn acquire_at(
        &self,
        lock_id: &str,
        holder_id: &str,
        ttl: Duration,
        now: Instant,
    ) -> Result<Option<LockLease>, String> {
        validate_request(lock_id, holder_id, ttl)?;
        let expires_at = now
            .checked_add(ttl)
            .ok_or_else(|| "distributed lock TTL exceeds the monotonic clock range".to_string())?;

        let mut locks = self
            .locks
            .lock()
            .map_err(|_| "distributed lock state is poisoned".to_string())?;
        if locks.get(lock_id).is_some_and(|held| held.expires_at > now) {
            // Same-holder reacquisition is not re-entrancy. A second
            // acquisition must not overwrite the first acquisition's fence.
            return Ok(None);
        }
        // Expired entries are removed before a new generation is issued.
        locks.remove(lock_id);

        let fencing_token = self
            .next_fencing_token
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current.checked_add(1)
            })
            .map_err(|_| "distributed lock fencing-token space exhausted".to_string())?;
        let lease_token = uuid::Uuid::new_v4().to_string();
        locks.insert(
            lock_id.to_string(),
            HeldLease {
                holder_id: holder_id.to_string(),
                lease_token: lease_token.clone(),
                fencing_token,
                expires_at,
            },
        );

        Ok(Some(LockLease {
            lock_id: lock_id.to_string(),
            holder_id: holder_id.to_string(),
            ttl,
            fencing_token,
            lease_token,
        }))
    }

    fn release_lease(&self, lease: &LockLease) -> Result<bool, String> {
        let mut locks = self
            .locks
            .lock()
            .map_err(|_| "distributed lock state is poisoned".to_string())?;
        let matches = locks.get(&lease.lock_id).is_some_and(|held| {
            held.holder_id == lease.holder_id
                && held.lease_token == lease.lease_token
                && held.fencing_token == lease.fencing_token
        });
        if matches {
            locks.remove(&lease.lock_id);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn renew_at(&self, lease: &LockLease, now: Instant) -> Result<bool, String> {
        validate_request(&lease.lock_id, &lease.holder_id, lease.ttl)?;
        let renewed_expiry = now
            .checked_add(lease.ttl)
            .ok_or_else(|| "distributed lock TTL exceeds the monotonic clock range".to_string())?;
        let mut locks = self
            .locks
            .lock()
            .map_err(|_| "distributed lock state is poisoned".to_string())?;
        match locks.get_mut(&lease.lock_id) {
            Some(held)
                if held.holder_id == lease.holder_id
                    && held.lease_token == lease.lease_token
                    && held.fencing_token == lease.fencing_token
                    && held.expires_at > now =>
            {
                held.expires_at = renewed_expiry;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

fn validate_request(lock_id: &str, holder_id: &str, ttl: Duration) -> Result<(), String> {
    if lock_id.trim().is_empty() {
        return Err("distributed lock ID must not be empty".to_string());
    }
    if holder_id.trim().is_empty() {
        return Err("distributed lock holder ID must not be empty".to_string());
    }
    if lock_id.len() > MAX_LOCK_ID_BYTES {
        return Err("distributed lock ID exceeds the supported length".to_string());
    }
    if holder_id.len() > MAX_HOLDER_ID_BYTES {
        return Err("distributed lock holder ID exceeds the supported length".to_string());
    }
    if ttl.is_zero() {
        return Err("distributed lock TTL must be greater than zero".to_string());
    }
    // Redis PX uses a signed 64-bit millisecond argument. Validate the same
    // bound for all implementations so backend behavior cannot diverge.
    let ttl_ms = ttl.as_millis();
    if ttl_ms == 0 || ttl_ms > i64::MAX as u128 {
        return Err("distributed lock TTL is outside the supported range".to_string());
    }
    Ok(())
}

impl DistributedLock for InMemoryDistributedLock {
    async fn acquire(
        &self,
        lock_id: &str,
        holder_id: &str,
        ttl: Duration,
    ) -> Result<Option<LockLease>, String> {
        self.acquire_at(lock_id, holder_id, ttl, Instant::now())
    }

    async fn release(&self, lease: &LockLease) -> Result<bool, String> {
        self.release_lease(lease)
    }

    async fn renew(&self, lease: &LockLease) -> Result<bool, String> {
        self.renew_at(lease, Instant::now())
    }
}

#[cfg(feature = "redis")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RedisLockCapabilities {
    pub atomic_lua_admission: bool,
    pub cluster_hash_slot_safe: bool,
    pub ttl_backed_lease: bool,
    pub multiplexed_connection: bool,
    /// The adapter currently owns one multiplexed connection, not a bounded
    /// managed pool. This is reported explicitly rather than overstated.
    pub bounded_connection_pool: bool,
    /// The current adapter does not own a managed reconnecting connection
    /// manager; callers must recreate it after terminal connection loss.
    pub managed_reconnect: bool,
    /// A script timeout may occur after Redis applied the command; callers
    /// must treat acquire errors as potentially ambiguous and wait for TTL or
    /// reconcile before retrying.
    pub acquire_outcome_can_be_ambiguous: bool,
    /// False by design: an asynchronously replicated Redis counter can roll
    /// back after failover. Use `FencedLockCoordinator` with PostgreSQL/MySQL.
    pub durable_resource_fencing: bool,
}

#[cfg(feature = "redis")]
impl RedisLockCapabilities {
    pub const CURRENT: Self = Self {
        atomic_lua_admission: true,
        cluster_hash_slot_safe: true,
        ttl_backed_lease: true,
        multiplexed_connection: true,
        bounded_connection_pool: false,
        managed_reconnect: false,
        acquire_outcome_can_be_ambiguous: true,
        durable_resource_fencing: false,
    };
}

#[cfg(feature = "redis")]
pub struct RedisDistributedLock {
    // MultiplexedConnection is cloneable and internally multiplexes requests.
    // Cloning per operation avoids a process-wide mutex bottleneck.
    conn: redis::aio::MultiplexedConnection,
    prefix: String,
}

#[cfg(feature = "redis")]
impl RedisDistributedLock {
    /// Connect using Redis' multiplexed async connection. A synchronous
    /// `redis::Connection` inside an async method blocks a Tokio worker and
    /// serializes unrelated lock operations; this constructor avoids that.
    pub async fn new(url: &str) -> Result<Self, String> {
        let client = redis::Client::open(url).map_err(|e| format!("invalid Redis URL: {e}"))?;
        let conn = client
            .get_multiplexed_async_connection()
            .await
            .map_err(|e| format!("Redis connection failed: {e}"))?;
        Ok(Self {
            conn,
            prefix: "eghil:lock:".to_string(),
        })
    }

    /// Capability declaration. The Redis-issued token is local to the
    /// configured Redis durability/failover topology and MUST NOT be used as
    /// the sole fence for irreversible resource writes.
    pub const fn capabilities(&self) -> RedisLockCapabilities {
        RedisLockCapabilities::CURRENT
    }

    pub fn with_prefix(mut self, prefix: impl Into<String>) -> Result<Self, String> {
        // Prefixes are configuration, but still cross a Redis key boundary:
        // reject braces/control characters and bound their length rather than
        // silently rewriting an operator's intended namespace.
        let prefix = prefix.into();
        if prefix.trim().is_empty()
            || prefix.len() > 128
            || prefix
                .bytes()
                .any(|b| b == b'{' || b == b'}' || b == 0 || b.is_ascii_control())
        {
            return Err(
                "Redis lock prefix is empty, oversized, or contains reserved/control characters"
                    .into(),
            );
        }
        self.prefix = prefix;
        Ok(self)
    }

    fn slot_component(lock_id: &str) -> String {
        // Hex encoding prevents braces or separators in user lock IDs from
        // injecting a Redis Cluster hash tag.
        let mut encoded = String::with_capacity(lock_id.len() * 2);
        for byte in lock_id.as_bytes() {
            use std::fmt::Write as _;
            let _ = write!(encoded, "{byte:02x}");
        }
        encoded
    }

    fn key(&self, lock_id: &str) -> String {
        let slot = Self::slot_component(lock_id);
        format!("{}{{{}}}:lease", self.prefix, slot)
    }

    fn fence_key(&self, lock_id: &str) -> String {
        let slot = Self::slot_component(lock_id);
        format!("{}{{{}}}:fence", self.prefix, slot)
    }
}

#[cfg(feature = "redis")]
impl DistributedLock for RedisDistributedLock {
    async fn acquire(
        &self,
        lock_id: &str,
        holder_id: &str,
        ttl: Duration,
    ) -> Result<Option<LockLease>, String> {
        validate_request(lock_id, holder_id, ttl)?;
        let ttl_ms = i64::try_from(ttl.as_millis())
            .map_err(|_| "distributed lock TTL is outside the Redis PX range".to_string())?;
        let key = self.key(lock_id);
        let fence_key = self.fence_key(lock_id);
        let lease_token = uuid::Uuid::new_v4().to_string();
        let mut conn = self.conn.clone();

        // Lock admission and fence allocation are one Redis script. The
        // fencing counter is never given a TTL. Its monotonicity is only as
        // strong as the Redis deployment's persistence/failover guarantees;
        // irreversible protected writes must use a separate durable authority.
        // Any script transport error is an ambiguous outcome: Redis may have
        // run the script before the socket timed out. Do not blindly retry;
        // the caller must let the lease TTL elapse or reconcile it safely.
        const SCRIPT: &str = r#"
            if redis.call('EXISTS', KEYS[1]) ~= 0 then
                return false
            end
            local fence = redis.call('INCR', KEYS[2])
            redis.call('SET', KEYS[1], ARGV[1] .. ':' .. tostring(fence), 'PX', ARGV[2])
            return fence
        "#;
        let fencing_token: Option<u64> = redis::Script::new(SCRIPT)
            .key(key)
            .key(fence_key)
            .arg(&lease_token)
            .arg(ttl_ms)
            .invoke_async(&mut conn)
            .await
            .map_err(|e| format!("Redis lock acquire script failed: {e}"))?;

        Ok(fencing_token.map(|fencing_token| LockLease {
            lock_id: lock_id.to_string(),
            holder_id: holder_id.to_string(),
            ttl,
            fencing_token,
            lease_token,
        }))
    }

    async fn release(&self, lease: &LockLease) -> Result<bool, String> {
        const SCRIPT: &str = r#"
            if redis.call('GET', KEYS[1]) == ARGV[1] then
                return redis.call('DEL', KEYS[1])
            end
            return 0
        "#;
        let mut conn = self.conn.clone();
        let lease_value = format!("{}:{}", lease.lease_token, lease.fencing_token);
        let released: i32 = redis::Script::new(SCRIPT)
            .key(self.key(&lease.lock_id))
            .arg(lease_value)
            .invoke_async(&mut conn)
            .await
            .map_err(|e| format!("Redis lock release script failed: {e}"))?;
        Ok(released == 1)
    }

    async fn renew(&self, lease: &LockLease) -> Result<bool, String> {
        const SCRIPT: &str = r#"
            if redis.call('GET', KEYS[1]) == ARGV[1] then
                return redis.call('PEXPIRE', KEYS[1], ARGV[2])
            end
            return 0
        "#;
        let ttl_ms = i64::try_from(lease.ttl.as_millis())
            .map_err(|_| "distributed lock TTL is outside the Redis PX range".to_string())?;
        let mut conn = self.conn.clone();
        let lease_value = format!("{}:{}", lease.lease_token, lease.fencing_token);
        let renewed: i32 = redis::Script::new(SCRIPT)
            .key(self.key(&lease.lock_id))
            .arg(lease_value)
            .arg(ttl_ms)
            .invoke_async(&mut conn)
            .await
            .map_err(|e| format!("Redis lock renewal script failed: {e}"))?;
        Ok(renewed == 1)
    }
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "redis")]
    #[test]
    fn redis_capabilities_do_not_claim_durable_resource_fencing() {
        assert!(!RedisLockCapabilities::CURRENT.durable_resource_fencing);
        assert!(RedisLockCapabilities::CURRENT.atomic_lua_admission);
        assert!(RedisLockCapabilities::CURRENT.cluster_hash_slot_safe);
    }

    use super::*;

    #[test]
    fn same_holder_cannot_overwrite_an_existing_acquisition() {
        let locks = InMemoryDistributedLock::new();
        let now = Instant::now();
        let first = locks
            .acquire_at("billing.close", "worker-1", Duration::from_secs(30), now)
            .unwrap()
            .expect("first acquisition succeeds");
        let second = locks
            .acquire_at("billing.close", "worker-1", Duration::from_secs(30), now)
            .unwrap();
        assert!(
            second.is_none(),
            "holder identity does not imply re-entrancy"
        );
        assert!(locks.release_lease(&first).unwrap());
    }

    #[test]
    fn stale_lease_cannot_release_or_renew_a_successor() {
        let locks = InMemoryDistributedLock::new();
        let t0 = Instant::now();
        let old = locks
            .acquire_at("invoice:42", "worker-1", Duration::from_secs(5), t0)
            .unwrap()
            .unwrap();
        let t1 = t0 + Duration::from_secs(6);
        let current = locks
            .acquire_at("invoice:42", "worker-1", Duration::from_secs(30), t1)
            .unwrap()
            .unwrap();

        assert!(current.fencing_token > old.fencing_token);
        assert!(!locks.release_lease(&old).unwrap());
        assert!(!locks.renew_at(&old, t1).unwrap());
        assert!(locks.renew_at(&current, t1).unwrap());
        assert!(locks.release_lease(&current).unwrap());
    }

    #[test]
    fn expired_lease_cannot_be_revived() {
        let locks = InMemoryDistributedLock::new();
        let t0 = Instant::now();
        let lease = locks
            .acquire_at("scheduler:tick", "scheduler-1", Duration::from_secs(1), t0)
            .unwrap()
            .unwrap();
        assert!(!locks.renew_at(&lease, t0 + Duration::from_secs(1)).unwrap());
    }

    #[test]
    fn invalid_lock_requests_fail_closed() {
        let locks = InMemoryDistributedLock::new();
        let now = Instant::now();
        assert!(locks
            .acquire_at("", "worker", Duration::from_secs(1), now)
            .is_err());
        assert!(locks
            .acquire_at("lock", " ", Duration::from_secs(1), now)
            .is_err());
        assert!(locks
            .acquire_at("lock", "worker", Duration::ZERO, now)
            .is_err());
        assert!(locks
            .acquire_at(
                &"x".repeat(MAX_LOCK_ID_BYTES + 1),
                "worker",
                Duration::from_secs(1),
                now
            )
            .is_err());
        assert!(locks
            .acquire_at(
                "lock",
                &"w".repeat(MAX_HOLDER_ID_BYTES + 1),
                Duration::from_secs(1),
                now
            )
            .is_err());
    }

    #[test]
    fn fencing_tokens_increase_after_expiry() {
        let locks = InMemoryDistributedLock::new();
        let t0 = Instant::now();
        let first = locks
            .acquire_at("resource", "worker-a", Duration::from_secs(2), t0)
            .unwrap()
            .unwrap();
        let second = locks
            .acquire_at(
                "resource",
                "worker-b",
                Duration::from_secs(2),
                t0 + Duration::from_secs(3),
            )
            .unwrap()
            .unwrap();
        assert!(second.fencing_token > first.fencing_token);
    }
}
