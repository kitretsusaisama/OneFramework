//! Integration tests for Real-Time Event Fabric & WebSockets Cluster Hub (P9.1).

use kernel::identity::{PrincipalId, TenantId};
use platform_services::realtime::{tenant_channel, RealtimeEvent, RealtimeHub, CHANNEL_CAPACITY};
use serde_json::json;

#[tokio::test]
async fn test_realtime_broadcast_multi_tenant_isolation() {
    let hub = RealtimeHub::new();
    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();

    let user_a = PrincipalId::new();
    let user_b = PrincipalId::new();

    let channel_a = tenant_channel(tenant_a, "orders");
    let channel_b = tenant_channel(tenant_b, "orders");

    // User A subscribes to Tenant A's channel
    let mut rx_a = hub
        .subscribe(tenant_a, &user_a, &channel_a)
        .await
        .expect("User A subscription should succeed");

    // User B subscribes to Tenant B's channel
    let mut rx_b = hub
        .subscribe(tenant_b, &user_b, &channel_b)
        .await
        .expect("User B subscription should succeed");

    // Publish event on Tenant A's channel
    let event_a = RealtimeEvent::new(
        &channel_a,
        "order.created",
        json!({"order_id": "ord-123", "amount": 99.50}),
    );
    hub.publish(event_a.clone()).await.unwrap();

    // User A receives event A
    let received_a = rx_a.recv().await.expect("User A should receive event");
    assert_eq!(received_a.event, "order.created");
    assert_eq!(received_a.payload["order_id"], "ord-123");

    // User B receives NOTHING (channel B remains isolated)
    assert!(rx_b.try_recv().is_err());
}

#[tokio::test]
async fn test_realtime_websocket_authz_handshake() {
    let hub = RealtimeHub::new();
    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();
    let attacker = PrincipalId::new();

    let channel_a = tenant_channel(tenant_a, "confidential_chat");

    // Attacker belonging to Tenant B attempts to subscribe to Tenant A's channel
    let err = hub
        .subscribe(tenant_b, &attacker, &channel_a)
        .await
        .expect_err("Cross-tenant channel subscription must be denied");

    assert_eq!(err.code, "REALTIME_TENANT_MISMATCH");
}

#[tokio::test]
async fn test_realtime_slow_consumer_backpressure_eviction() {
    let hub = RealtimeHub::new();
    let tenant_id = TenantId::new();
    let slow_client = PrincipalId::new();
    let channel = tenant_channel(tenant_id, "telemetry_stream");

    let mut rx_slow = hub
        .subscribe(tenant_id, &slow_client, &channel)
        .await
        .unwrap();

    // Publish more than CHANNEL_CAPACITY (256) events to overflow the slow consumer's buffer
    for i in 0..(CHANNEL_CAPACITY + 10) {
        let event = RealtimeEvent::new(&channel, "metric.tick", json!({"seq": i}));
        hub.publish(event).await.unwrap();
    }

    // The slow consumer detects that it lagged behind and dropped frames
    match rx_slow.recv().await {
        Err(tokio::sync::broadcast::error::RecvError::Lagged(dropped_count)) => {
            assert!(
                dropped_count > 0,
                "Slow consumer dropped frames under backpressure"
            );
        }
        Ok(_) => panic!("Expected lagged error due to capacity overflow"),
        Err(e) => panic!("Unexpected error: {:?}", e),
    }

    // After dropping old frames, subsequent reads catch up cleanly
    let next_event = rx_slow.recv().await.expect("Next frame should be readable");
    assert_eq!(next_event.event, "metric.tick");
}

#[tokio::test]
async fn test_realtime_presence_channel_membership() {
    let hub = RealtimeHub::new();
    let tenant_id = TenantId::new();
    let doctor = PrincipalId::new();
    let patient = PrincipalId::new();

    // Doctor joins room
    let members = hub
        .join_presence(
            tenant_id,
            "consultation_room_101",
            doctor.clone(),
            json!({"role": "physician"}),
        )
        .await
        .unwrap();
    assert_eq!(members.len(), 1);

    // Patient joins room
    let members = hub
        .join_presence(
            tenant_id,
            "consultation_room_101",
            patient.clone(),
            json!({"role": "patient"}),
        )
        .await
        .unwrap();
    assert_eq!(members.len(), 2);

    let active_set = hub
        .get_presence_members(tenant_id, "consultation_room_101")
        .await;
    assert!(active_set.contains(&doctor));
    assert!(active_set.contains(&patient));

    // Patient leaves
    let remaining = hub
        .leave_presence(tenant_id, "consultation_room_101", &patient)
        .await;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0], doctor);
}
