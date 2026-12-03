#![cfg(feature = "redis")]

use adapters::RedisRateLimitStore;
use keel_foundation::RateLimitStore;
use std::sync::Arc;

/// Live proof across independent Redis connections. Run explicitly with
/// `KEEL_TEST_REDIS_URL=redis://... cargo test -p adapters --features redis --test kf09_redis_rate_limit_tests -- --ignored`.
#[tokio::test]
#[ignore = "requires a dedicated live Redis instance with bounded noeviction memory"]
async fn redis_enforces_shared_atomic_bucket_across_connections() {
    let url = std::env::var("KEEL_TEST_REDIS_URL").expect("set KEEL_TEST_REDIS_URL");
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
