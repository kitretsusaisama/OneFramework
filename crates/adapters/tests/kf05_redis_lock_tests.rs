#![cfg(feature = "redis")]

use adapters::{DistributedLock, RedisDistributedLock};
use std::time::Duration;

/// Live backend contract test. Run explicitly with REDIS_URL configured:
/// `cargo test -p adapters --features redis --test kf05_redis_lock_tests -- --ignored`.
#[tokio::test]
#[ignore = "requires a live Redis endpoint via REDIS_URL"]
async fn redis_expiry_turnover_rejects_stale_release_and_renewal() {
    let url = std::env::var("REDIS_URL").expect("REDIS_URL must be set for this live test");
    let lock = RedisDistributedLock::new(&url)
        .await
        .expect("Redis connection should be established")
        .with_prefix("kf05:test:")
        .expect("prefix is valid");
    let lock_id = format!("turnover:{}", uuid::Uuid::new_v4());

    let stale = lock
        .acquire(&lock_id, "worker-reused", Duration::from_millis(100))
        .await
        .expect("first acquire should execute")
        .expect("first lease should be acquired");
    tokio::time::sleep(Duration::from_millis(180)).await;

    let current = lock
        .acquire(&lock_id, "worker-reused", Duration::from_secs(5))
        .await
        .expect("successor acquire should execute")
        .expect("successor lease should be acquired after expiry");

    assert!(current.fencing_token > stale.fencing_token);
    assert!(!lock
        .release(&stale)
        .await
        .expect("stale release should execute"));
    assert!(!lock
        .renew(&stale)
        .await
        .expect("stale renew should execute"));
    assert!(lock
        .release(&current)
        .await
        .expect("current lease should release"));
}
