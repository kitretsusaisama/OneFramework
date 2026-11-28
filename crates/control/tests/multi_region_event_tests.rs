//! Integration tests for Multi-Region Event Routing and Consistency Tiers (Gate P14-REGION).

use control::regions::{ConsistencyTier, MultiRegionEventRouter, RoutingDecision};
use kernel::identity::RegionId;

#[test]
fn test_linearizable_write_routing_to_primary() {
    let us_east = RegionId::new("us-east-1").unwrap();
    let eu_central = RegionId::new("eu-central-1").unwrap();

    let router = MultiRegionEventRouter::new(us_east.clone());

    // 1. Write originating in primary region executes locally
    let decision_primary = router
        .evaluate_routing(&us_east, &ConsistencyTier::Linearizable, true)
        .unwrap();
    assert_eq!(decision_primary, RoutingDecision::ExecuteLocally);

    // 2. Write originating in secondary region is redirected to primary leader
    let decision_secondary = router
        .evaluate_routing(&eu_central, &ConsistencyTier::Linearizable, true)
        .unwrap();
    assert_eq!(
        decision_secondary,
        RoutingDecision::RedirectToLeader(us_east.clone())
    );
}

#[test]
fn test_bounded_staleness_lag_enforcement() {
    let us_east = RegionId::new("us-east-1").unwrap();
    let ap_south = RegionId::new("ap-south-1").unwrap();

    let router = MultiRegionEventRouter::new(us_east);

    let tier = ConsistencyTier::BoundedStaleness { max_lag_ms: 500 };

    // 1. Replica lag is 120ms (within 500ms bound) -> Execute locally
    router.update_replication_lag(&ap_south, 120);
    let decision_healthy = router.evaluate_routing(&ap_south, &tier, false).unwrap();
    assert_eq!(decision_healthy, RoutingDecision::ExecuteLocally);

    // 2. Network congestion increases replica lag to 950ms (> 500ms bound) -> Stale read rejected fail-closed!
    router.update_replication_lag(&ap_south, 950);
    let decision_stale = router.evaluate_routing(&ap_south, &tier, false).unwrap();
    assert_eq!(
        decision_stale,
        RoutingDecision::RejectStaleRead {
            current_lag_ms: 950,
            max_permitted_ms: 500,
        }
    );
}

#[test]
fn test_leader_failover_updates_routing() {
    let us_east = RegionId::new("us-east-1").unwrap();
    let eu_central = RegionId::new("eu-central-1").unwrap();

    let router = MultiRegionEventRouter::new(us_east.clone());

    // Failover: eu_central promoted to primary leader
    router.set_primary_leader(eu_central.clone());

    // Writes in eu_central now execute locally
    let decision_eu = router
        .evaluate_routing(&eu_central, &ConsistencyTier::Linearizable, true)
        .unwrap();
    assert_eq!(decision_eu, RoutingDecision::ExecuteLocally);

    // Writes in us_east now redirect to eu_central
    let decision_us = router
        .evaluate_routing(&us_east, &ConsistencyTier::Linearizable, true)
        .unwrap();
    assert_eq!(
        decision_us,
        RoutingDecision::RedirectToLeader(eu_central)
    );
}
