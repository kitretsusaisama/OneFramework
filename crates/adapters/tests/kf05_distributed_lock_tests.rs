use adapters::{DistributedLock, InMemoryDistributedLock};
use std::time::Duration;

#[tokio::test]
async fn live_acquisition_is_exclusive_even_for_reused_holder_id() {
    let locks = InMemoryDistributedLock::new();
    let first = locks
        .acquire("job:billing", "worker-7", Duration::from_secs(10))
        .await
        .expect("acquire succeeds")
        .expect("first lease is granted");

    let second = locks
        .acquire("job:billing", "worker-7", Duration::from_secs(10))
        .await
        .expect("second acquire is evaluated");
    assert!(second.is_none(), "holder ID reuse is not re-entrancy");
    assert!(locks.release(&first).await.unwrap());
}

#[tokio::test]
async fn stale_lease_cannot_release_or_renew_new_owner() {
    let locks = InMemoryDistributedLock::new();
    let old = locks
        .acquire("scheduler:daily", "scheduler-1", Duration::from_millis(20))
        .await
        .unwrap()
        .unwrap();
    tokio::time::sleep(Duration::from_millis(40)).await;

    let current = locks
        .acquire("scheduler:daily", "scheduler-1", Duration::from_secs(5))
        .await
        .unwrap()
        .unwrap();
    assert!(current.fencing_token > old.fencing_token);
    assert!(!locks.release(&old).await.unwrap());
    assert!(!locks.renew(&old).await.unwrap());
    assert!(locks.renew(&current).await.unwrap());
    assert!(locks.release(&current).await.unwrap());
}

#[tokio::test]
async fn invalid_ttl_and_empty_identity_fail_closed() {
    let locks = InMemoryDistributedLock::new();
    assert!(locks
        .acquire("resource", "worker", Duration::ZERO)
        .await
        .is_err());
    assert!(locks
        .acquire("", "worker", Duration::from_secs(1))
        .await
        .is_err());
    assert!(locks
        .acquire("resource", " ", Duration::from_secs(1))
        .await
        .is_err());
}
