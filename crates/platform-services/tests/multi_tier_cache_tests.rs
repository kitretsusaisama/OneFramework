//! Integration tests for Distributed Multi-Tier Caching, Tagged Invalidation & Stampede Suppression (P9.2).

use platform_services::cache::TaggedCacheService;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ClinicSchedule {
    doctor_id: String,
    slots: Vec<String>,
}

#[tokio::test]
async fn test_multi_tier_cache_basic_put_get() {
    let cache = TaggedCacheService::new();
    let schedule = ClinicSchedule {
        doctor_id: "doc-101".into(),
        slots: vec!["09:00".into(), "10:00".into(), "11:00".into()],
    };

    cache
        .put(
            "clinic:doc-101:schedule",
            &schedule,
            &["appointments"],
            Some(Duration::from_secs(60)),
        )
        .await
        .unwrap();

    let fetched: Option<ClinicSchedule> = cache.get("clinic:doc-101:schedule").await.unwrap();

    assert_eq!(fetched, Some(schedule));
}

#[tokio::test]
async fn test_tagged_cache_invalidation_isolation() {
    let cache = TaggedCacheService::new();

    // 1. Store appointments and billing records tagged appropriately
    cache
        .put(
            "appts:1",
            &"AppointmentData1",
            &["tenant:1", "appointments"],
            None,
        )
        .await
        .unwrap();
    cache
        .put(
            "appts:2",
            &"AppointmentData2",
            &["tenant:1", "appointments"],
            None,
        )
        .await
        .unwrap();
    cache
        .put("billing:1", &"InvoiceData1", &["tenant:1", "billing"], None)
        .await
        .unwrap();

    // Verify all 3 present
    assert!(cache.get::<String>("appts:1").await.unwrap().is_some());
    assert!(cache.get::<String>("appts:2").await.unwrap().is_some());
    assert!(cache.get::<String>("billing:1").await.unwrap().is_some());

    // 2. Invalidate ONLY tag "appointments"
    cache.flush_tag("appointments").await;

    // 3. Appointments are instantly invalidated without key scanning
    assert!(cache.get::<String>("appts:1").await.unwrap().is_none());
    assert!(cache.get::<String>("appts:2").await.unwrap().is_none());

    // Billing record remains completely intact and unaffected
    let billing = cache.get::<String>("billing:1").await.unwrap();
    assert_eq!(billing, Some("InvoiceData1".to_string()));
}

#[tokio::test]
async fn test_singleflight_stampede_suppression() {
    let cache = Arc::new(TaggedCacheService::new());
    let db_query_count = Arc::new(AtomicUsize::new(0));

    // Simulate 20 concurrent tasks all hitting cache.remember for the same missing key
    let mut tasks = Vec::new();

    for _ in 0..20 {
        let c = Arc::clone(&cache);
        let q_count = Arc::clone(&db_query_count);

        let handle = tokio::spawn(async move {
            c.remember(
                "expensive:report:annual",
                &["reports"],
                Some(Duration::from_secs(60)),
                || async move {
                    // Simulate non-trivial database query latency
                    tokio::time::sleep(Duration::from_millis(30)).await;
                    q_count.fetch_add(1, Ordering::SeqCst);
                    Ok("AggregatedReportPayload".to_string())
                },
            )
            .await
        });
        tasks.push(handle);
    }

    for task in tasks {
        let res = task.await.unwrap().unwrap();
        assert_eq!(res, "AggregatedReportPayload");
    }

    // Singleflight ensures that across 20 concurrent requests, exactly 1 query executed!
    assert_eq!(db_query_count.load(Ordering::SeqCst), 1);
}
