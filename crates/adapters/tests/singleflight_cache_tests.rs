use adapters::cache::{CompositeCacheKey, SingleFlight};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::time::{sleep, Duration};

#[test]
fn test_composite_cache_key_tenant_isolation() {
    let key1 = CompositeCacheKey::new(104, "tenant-a", "org-finance", "users:all");
    let key2 = CompositeCacheKey::new(104, "tenant-b", "org-finance", "users:all");
    let key3 = CompositeCacheKey::new(105, "tenant-a", "org-finance", "users:all");

    // Every component is length-prefixed (`t<len>:<value>`): raw delimiter
    // concatenation lets a tenant or scope containing ':' collide with another
    // key, so the prefix is part of the contract, not decoration.
    // "tenant-a" is 8 bytes; "org-finance" is 11; "users:all" is 9.
    assert_eq!(
        key1.to_storage_key(),
        "kdef:e104:t8:tenant-a:s11:org-finance:u9:users:all"
    );
    assert_eq!(
        key2.to_storage_key(),
        "kdef:e104:t8:tenant-b:s11:org-finance:u9:users:all"
    );
    assert_eq!(
        key3.to_storage_key(),
        "kdef:e105:t8:tenant-a:s11:org-finance:u9:users:all"
    );

    // Guaranteed separation
    assert_ne!(key1.to_storage_key(), key2.to_storage_key());
    assert_ne!(key1.to_storage_key(), key3.to_storage_key());
}

#[tokio::test]
async fn test_singleflight_stampede_deduplication() {
    let sf = Arc::new(SingleFlight::<String>::new());
    let db_call_counter = Arc::new(AtomicUsize::new(0));

    let mut handles = Vec::new();

    // Spawn 50 concurrent tasks querying for the same missing key simultaneously
    for _ in 0..50 {
        let sf = Arc::clone(&sf);
        let counter = Arc::clone(&db_call_counter);
        handles.push(tokio::spawn(async move {
            sf.execute("expensive:report:2026", || async move {
                // Simulate expensive DB query taking 50ms
                sleep(Duration::from_millis(50)).await;
                counter.fetch_add(1, Ordering::SeqCst);
                Ok("computed_report_data_v1".to_string())
            })
            .await
        }));
    }

    for h in handles {
        let res = h.await.unwrap().expect("query must succeed");
        assert_eq!(res, "computed_report_data_v1");
    }

    // Crucial Invariant: The expensive database query was executed EXACTLY ONCE!
    assert_eq!(
        db_call_counter.load(Ordering::SeqCst),
        1,
        "SingleFlight must deduplicate 50 concurrent requests into 1 execution"
    );
}
