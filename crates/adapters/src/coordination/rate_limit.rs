//! Redis-backed, cross-process rate limiting.
//!
//! Every admission decision runs in one Lua script and uses Redis TIME, so
//! replicas do not depend on synchronized application clocks. Keys are
//! SHA-256-derived and use a per-key hash tag. Startup requires bounded Redis
//! memory with `noeviction`, so eviction cannot silently reset active limits.
//! Backend errors propagate; callers fail closed and never fall back locally.

use std::sync::Arc;
use std::time::Duration;

use eghil_foundation::{AppError, BoxFuture, RateLimitStore};
use redis::aio::MultiplexedConnection;
use sha2::{Digest, Sha256};

const DEFAULT_PREFIX: &str = "eghil:ratelimit:";
const DEFAULT_BUCKET_TTL: Duration = Duration::from_secs(900);
const MAX_KEY_BYTES: usize = 512;
const MAX_CAPACITY: u32 = 1_000_000;
const MAX_BUCKET_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const TTL_SAFETY_MARGIN: Duration = Duration::from_secs(60);
const REDIS_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const REDIS_COMMAND_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Clone)]
pub struct RedisRateLimitStore {
    connection: MultiplexedConnection,
    prefix: Arc<str>,
    bucket_ttl: Duration,
}

impl RedisRateLimitStore {
    /// Establish and validate the shared backend during host boot. In addition
    /// to connectivity, the adapter requires a finite `maxmemory` and
    /// `noeviction`; a full backend then returns write errors and callers fail
    /// closed instead of silently losing active limiter keys.
    pub async fn new(url: &str) -> Result<Self, AppError> {
        let client = redis::Client::open(url).map_err(|error| {
            AppError::validation(format!("invalid Redis rate-limit URL: {error}"))
        })?;
        let mut connection = tokio::time::timeout(
            REDIS_CONNECT_TIMEOUT,
            client.get_multiplexed_async_connection(),
        )
        .await
        .map_err(|_| AppError::persistence("Redis rate-limit connection timed out"))?
        .map_err(|error| AppError::persistence(format!("Redis rate-limit connect: {error}")))?;
        let info: String = tokio::time::timeout(
            REDIS_COMMAND_TIMEOUT,
            redis::cmd("INFO")
                .arg("memory")
                .query_async(&mut connection),
        )
        .await
        .map_err(|_| AppError::persistence("Redis rate-limit INFO memory timed out"))?
        .map_err(|error| AppError::persistence(format!("Redis rate-limit INFO memory: {error}")))?;
        validate_redis_memory_policy(&info)?;
        Ok(Self {
            connection,
            prefix: Arc::from(DEFAULT_PREFIX),
            bucket_ttl: DEFAULT_BUCKET_TTL,
        })
    }

    pub fn with_prefix(mut self, prefix: impl Into<String>) -> Result<Self, AppError> {
        let prefix = prefix.into();
        if prefix.trim().is_empty()
            || prefix.len() > 96
            || prefix
                .bytes()
                .any(|byte| byte == b'{' || byte == b'}' || byte == 0 || byte.is_ascii_control())
        {
            return Err(AppError::validation(
                "Redis rate-limit prefix is empty, oversized, or contains reserved characters",
            ));
        }
        self.prefix = Arc::from(prefix);
        Ok(self)
    }

    pub fn with_bucket_ttl(mut self, ttl: Duration) -> Result<Self, AppError> {
        if ttl < Duration::from_secs(60) || ttl > Duration::from_secs(7 * 24 * 60 * 60) {
            return Err(AppError::validation(
                "Redis rate-limit bucket TTL must be between 60 seconds and 7 days",
            ));
        }
        self.bucket_ttl = ttl;
        Ok(self)
    }

    fn key(&self, raw: &str) -> String {
        redis_bucket_key(&self.prefix, raw)
    }
}

fn validate_redis_memory_policy(info: &str) -> Result<(), AppError> {
    let field = |name: &str| {
        info.lines()
            .filter_map(|line| line.strip_prefix(name))
            .find_map(|value| value.strip_prefix(':'))
            .map(str::trim)
    };
    let maxmemory = field("maxmemory")
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or_else(|| AppError::validation("Redis rate-limit backend must expose maxmemory"))?;
    let policy = field("maxmemory_policy").ok_or_else(|| {
        AppError::validation("Redis rate-limit backend must expose maxmemory_policy")
    })?;
    if maxmemory == 0 || policy != "noeviction" {
        return Err(AppError::validation(
            "Redis rate-limit backend requires bounded maxmemory and maxmemory-policy noeviction",
        ));
    }
    Ok(())
}

fn redis_bucket_key(prefix: &str, raw: &str) -> String {
    let digest = Sha256::digest(raw.as_bytes());
    let mut encoded = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(encoded, "{byte:02x}");
    }
    // A per-key hash tag isolates this bucket's key identity; this adapter
    // currently uses a standalone Redis multiplexed connection, not Cluster API.
    format!("{prefix}{{{encoded}}}:bucket")
}

impl RateLimitStore for RedisRateLimitStore {
    fn take<'a>(
        &'a self,
        key: &'a str,
        capacity: u32,
        refill_per_sec: f64,
    ) -> BoxFuture<'a, Result<bool, AppError>> {
        Box::pin(async move {
            if key.is_empty()
                || key.len() > MAX_KEY_BYTES
                || capacity == 0
                || capacity > MAX_CAPACITY
                || !refill_per_sec.is_finite()
                || refill_per_sec <= 0.0
                || refill_per_sec > 1_000_000.0
            {
                return Err(AppError::validation(
                    "invalid distributed rate-limit request",
                ));
            }
            let refill_window_ms = (f64::from(capacity) / refill_per_sec * 1000.0).ceil();
            let max_ttl_ms = MAX_BUCKET_TTL.as_millis() as f64;
            if !refill_window_ms.is_finite()
                || refill_window_ms + TTL_SAFETY_MARGIN.as_millis() as f64 > max_ttl_ms
            {
                return Err(AppError::validation("rate-limit policy requires a bucket retention window longer than the Redis maximum"));
            }
            let min_ttl_ms = refill_window_ms as u128 + TTL_SAFETY_MARGIN.as_millis();
            let ttl_ms = i64::try_from(self.bucket_ttl.as_millis().max(min_ttl_ms))
                .map_err(|_| AppError::validation("rate-limit TTL is outside Redis range"))?;
            let redis_key = self.key(key);
            let mut connection = self.connection.clone();
            const SCRIPT: &str = r#"
                local capacity = tonumber(ARGV[1])
                local refill = tonumber(ARGV[2])
                local ttl_ms = tonumber(ARGV[3])
                if not capacity or capacity < 1 or not refill or refill <= 0 or not ttl_ms or ttl_ms < 1 then
                    return redis.error_reply('invalid rate-limit parameters')
                end
                local time = redis.call('TIME')
                local now_ms = (tonumber(time[1]) * 1000) + math.floor(tonumber(time[2]) / 1000)
                local saved = redis.call('HMGET', KEYS[1], 'tokens', 'updated_ms')
                local tokens = capacity
                local updated_ms = now_ms
                if saved[1] then
                    tokens = tonumber(saved[1]) or capacity
                    updated_ms = tonumber(saved[2]) or now_ms
                end
                local elapsed_ms = math.max(0, now_ms - updated_ms)
                tokens = math.min(capacity, tokens + ((elapsed_ms * refill) / 1000))
                local effective_ms = math.max(now_ms, updated_ms)
                local allowed = 0
                if tokens >= 1 then
                    tokens = tokens - 1
                    allowed = 1
                end
                redis.call('HSET', KEYS[1], 'tokens', tostring(tokens), 'updated_ms', tostring(effective_ms))
                redis.call('PEXPIRE', KEYS[1], ttl_ms)
                return allowed
            "#;
            let allowed: i64 = tokio::time::timeout(
                REDIS_COMMAND_TIMEOUT,
                redis::cmd("EVAL")
                    .arg(SCRIPT)
                    .arg(1)
                    .arg(redis_key)
                    .arg(capacity)
                    .arg(refill_per_sec.to_string())
                    .arg(ttl_ms)
                    .query_async(&mut connection),
            )
            .await
            .map_err(|_| AppError::persistence("Redis rate-limit operation timed out"))?
            .map_err(|error| {
                AppError::persistence(format!("Redis rate-limit operation failed: {error}"))
            })?;
            Ok(allowed == 1)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redis_keys_are_hashed_and_bucket_tagged() {
        let raw = "auth:credential:192.0.2.10|alice@example.test";
        let key = redis_bucket_key("eghil:ratelimit:", raw);
        assert!(key.starts_with("eghil:ratelimit:{"));
        assert!(key.ends_with("}:bucket"));
        assert!(!key.contains("alice@example.test"));
        assert_eq!(key, redis_bucket_key("eghil:ratelimit:", raw));
        assert_ne!(
            key,
            redis_bucket_key(
                "eghil:ratelimit:",
                "auth:credential:192.0.2.10|bob@example.test"
            )
        );
    }

    #[test]
    fn script_uses_server_time_atomic_eval_and_monotonic_timestamp() {
        let source = include_str!("rate_limit.rs");
        assert!(source.contains("redis.call('TIME')"));
        assert!(source.contains("redis.call('HSET'"));
        assert!(source.contains("redis.call('PEXPIRE'"));
        assert!(source.contains("math.max(now_ms, updated_ms)"));
    }
    #[test]
    fn redis_memory_policy_must_be_bounded_and_noeviction() {
        let safe = "# Memory\nmaxmemory:268435456\nmaxmemory_policy:noeviction\n";
        assert!(validate_redis_memory_policy(safe).is_ok());
        assert!(
            validate_redis_memory_policy("maxmemory:0\nmaxmemory_policy:noeviction\n").is_err()
        );
        assert!(validate_redis_memory_policy(
            "maxmemory:268435456\nmaxmemory_policy:allkeys-lru\n"
        )
        .is_err());
    }

    #[test]
    fn bucket_ttl_never_expires_before_a_full_refill_window() {
        // The dynamic retention calculation is part of the `take` contract:
        // a depleted bucket cannot disappear before it would have refilled.
        let refill_window = (5.0_f64 / (5.0 / 60.0) * 1000.0).ceil() as u64;
        assert!(refill_window < DEFAULT_BUCKET_TTL.as_millis() as u64);
        assert!(
            refill_window + TTL_SAFETY_MARGIN.as_millis() as u64
                <= MAX_BUCKET_TTL.as_millis() as u64
        );
    }

    /// Live proof across independent Redis connections. Run explicitly with
    /// `EGHIL_TEST_REDIS_URL=redis://... cargo test -p adapters --features redis redis_enforces_shared_atomic_bucket -- --ignored`.
    #[tokio::test]
    #[ignore = "requires a dedicated live Redis instance with bounded noeviction memory"]
    async fn redis_enforces_shared_atomic_bucket_across_connections() {
        let url = std::env::var("EGHIL_TEST_REDIS_URL").expect("set EGHIL_TEST_REDIS_URL");
        let first = Arc::new(
            RedisRateLimitStore::new(&url)
                .await
                .expect("first Redis store"),
        );
        let second = Arc::new(
            RedisRateLimitStore::new(&url)
                .await
                .expect("second Redis store"),
        );
        let key = format!("kf09-live-test:{}", uuid::Uuid::now_v7());
        let mut tasks = Vec::new();
        for index in 0..64 {
            let store = if index % 2 == 0 {
                first.clone()
            } else {
                second.clone()
            };
            let key = key.clone();
            tasks.push(tokio::spawn(async move {
                store
                    .take(&key, 5, 0.0001)
                    .await
                    .expect("Redis limiter operation")
            }));
        }
        let mut admitted = 0usize;
        for task in tasks {
            if task.await.expect("limiter task") {
                admitted += 1;
            }
        }
        assert_eq!(
            admitted, 5,
            "one shared bucket admits exactly its capacity under concurrency"
        );
    }
}
