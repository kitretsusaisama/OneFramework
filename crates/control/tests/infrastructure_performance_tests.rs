use control::infrastructure::{
    DesiredResource, InfrastructureInventory, InfrastructureTelemetryCollector, ObservedResource,
    PlacementCandidateHost, PolicyPlacementEngine,
};
use kernel::infra::{
    ClusterId, ComputeKind, HardwareArchitecture, HostId, Jurisdiction, PlacementHardConstraints,
    PlacementSoftPreferences, ProviderId, WorkloadId, WorkloadPlacementRequest,
};
use std::time::Instant;

#[test]
fn test_infrastructure_placement_and_inventory_performance() {
    // 1. Benchmark placement decision across 50 candidate hosts
    let mut candidates = Vec::with_capacity(50);
    for i in 0..50 {
        candidates.push(PlacementCandidateHost {
            host_id: HostId::new(format!("host-{:03}", i)),
            cluster_id: ClusterId::new(format!("cluster-{:02}", i % 5)),
            provider_id: if i % 2 == 0 {
                ProviderId::kubernetes()
            } else {
                ProviderId::aws()
            },
            jurisdiction: Jurisdiction::EuGdpr,
            architecture: HardwareArchitecture::X86_64,
            compute_kind: ComputeKind::Container,
            available_cpu_cores: 8 + (i as u32 % 8),
            available_memory_mb: 16384 + (i as u64 * 512),
            cost_per_hour_micros: 20000 + (i as u64 * 500),
            network_latency_ms: 5 + (i as u32 % 20),
        });
    }

    let req = WorkloadPlacementRequest {
        workload_id: WorkloadId::new(),
        application_name: "high-throughput-service".to_string(),
        generation_id: "gen-v16-perf".to_string(),
        hard_constraints: PlacementHardConstraints {
            required_jurisdiction: Some(Jurisdiction::EuGdpr),
            required_architecture: Some(HardwareArchitecture::X86_64),
            required_compute_kind: Some(ComputeKind::Container),
            min_cpu_cores: 4,
            min_memory_mb: 8192,
            required_rollback_headroom_mb: 2048,
        },
        soft_preferences: PlacementSoftPreferences::default(),
    };

    let start_placement = Instant::now();
    let decision = PolicyPlacementEngine::evaluate_placement(&req, &candidates);
    let placement_duration = start_placement.elapsed();

    assert!(matches!(
        decision,
        control::infrastructure::PlacementDecision::Admitted { .. }
    ));
    // Placement must complete in under 5ms (typically < 100 microseconds)
    assert!(
        placement_duration.as_millis() < 5,
        "Placement took too long: {:?}",
        placement_duration
    );

    // 2. Benchmark drift detection across 500 inventory resources
    let inventory = InfrastructureInventory::new();
    for i in 0..500 {
        let res_id = format!("res-{:04}", i);
        inventory.set_desired(DesiredResource {
            resource_id: res_id.clone(),
            provider_id: ProviderId::kubernetes(),
            cluster_id: ClusterId::new("k8s-cluster"),
            cpu_cores: 2,
            memory_mb: 4096,
            network_isolated: true,
            version: 1,
        });
        inventory.record_observed(ObservedResource {
            resource_id: res_id,
            provider_id: ProviderId::kubernetes(),
            cluster_id: ClusterId::new("k8s-cluster"),
            cpu_cores: 2,
            memory_mb: 4096,
            network_isolated: true,
            status: "Running".to_string(),
            last_heartbeat_epoch_ms: 1_700_000_000,
        });
    }

    let start_drift = Instant::now();
    let drifts = inventory.detect_drift(1_700_000_005, 30_000);
    let drift_duration = start_drift.elapsed();

    assert_eq!(drifts.len(), 500);
    assert!(
        drift_duration.as_millis() < 50,
        "Drift detection took too long: {:?}",
        drift_duration
    );

    // 3. Telemetry exposition throughput
    let collector = InfrastructureTelemetryCollector::new();
    collector.set_active_hosts(500);
    collector.set_active_workloads(2500);
    collector.increment_drift_events(12);

    let start_telemetry = Instant::now();
    let exposition = collector.render_prometheus_exposition();
    let telemetry_duration = start_telemetry.elapsed();

    assert!(!exposition.is_empty());
    assert!(
        telemetry_duration.as_millis() < 5,
        "Telemetry exposition took too long: {:?}",
        telemetry_duration
    );
}
