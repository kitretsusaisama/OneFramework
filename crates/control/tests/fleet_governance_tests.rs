use control::fleet::{
    DesiredFleetState, FleetNode, FleetReconciler, FleetRolloutStatus, NodeRegistry,
};
use control::rollout::{CanaryMetrics, CanaryThresholds};
use kernel::identity::GenerationId;

#[test]
fn test_fleet_staged_rollout_convergence() {
    let mut registry = NodeRegistry::new();
    let gen_v1 = GenerationId::new();
    let gen_v2 = GenerationId::new();

    // Register 5 fleet nodes on gen_v1
    for i in 1..=5 {
        registry.register(FleetNode {
            node_id: format!("node-{:03}", i),
            address: format!("10.0.0.{}", i),
            active_generation: gen_v1,
            is_healthy: true,
        });
    }

    let desired = DesiredFleetState {
        target_generation: gen_v2,
        target_sequence: 10,
        baseline_generation: gen_v1,
        canary_percentage: 20, // 20% of 5 = 1 node
    };
    let thresholds = CanaryThresholds::default();

    // Step 1: Initial canary rollout step
    let step1 = FleetReconciler::reconcile_step(
        &mut registry,
        &desired,
        9, // current sequence = 9, desired = 10 (valid monotonic progression)
        None,
        &thresholds,
    );

    match step1 {
        FleetRolloutStatus::CanaryActive {
            canary_nodes,
            total_nodes,
        } => {
            assert_eq!(canary_nodes, 1);
            assert_eq!(total_nodes, 5);
        }
        other => panic!("Expected CanaryActive, got {:?}", other),
    }

    // Verify 1 node is on gen_v2 and 4 nodes on gen_v1
    let gen_v2_count = registry
        .healthy_nodes()
        .iter()
        .filter(|n| n.active_generation == gen_v2)
        .count();
    assert_eq!(gen_v2_count, 1);

    // Step 2: Healthy canary telemetry, promote remaining fleet
    let healthy_metrics = CanaryMetrics {
        total_requests: 10_000,
        failed_requests: 5, // 0.05% error rate, well within 1% threshold
        p99_latency_ms: 45,
    };

    let step2 = FleetReconciler::reconcile_step(
        &mut registry,
        &desired,
        9,
        Some(&healthy_metrics),
        &thresholds,
    );

    match step2 {
        FleetRolloutStatus::Converged {
            generation,
            node_count,
        } => {
            assert_eq!(generation, gen_v2);
            assert_eq!(node_count, 5);
        }
        other => panic!("Expected Converged, got {:?}", other),
    }

    // Verify all 5 nodes are now on gen_v2
    let all_v2 = registry
        .healthy_nodes()
        .iter()
        .all(|n| n.active_generation == gen_v2);
    assert!(all_v2);
}

#[test]
fn test_canary_failure_automated_rollback() {
    let mut registry = NodeRegistry::new();
    let gen_stable = GenerationId::new();
    let gen_faulty = GenerationId::new();

    // Register 4 fleet nodes on gen_stable
    for i in 1..=4 {
        registry.register(FleetNode {
            node_id: format!("node-{:03}", i),
            address: format!("10.0.1.{}", i),
            active_generation: gen_stable,
            is_healthy: true,
        });
    }

    let desired = DesiredFleetState {
        target_generation: gen_faulty,
        target_sequence: 15,
        baseline_generation: gen_stable,
        canary_percentage: 25, // 25% of 4 = 1 node
    };
    let thresholds = CanaryThresholds::default();

    // Step 1: Start canary
    let step1 = FleetReconciler::reconcile_step(&mut registry, &desired, 14, None, &thresholds);
    assert!(matches!(step1, FleetRolloutStatus::CanaryActive { .. }));

    // Step 2: Degraded telemetry arrives (high error rate = 12%)
    let degraded_metrics = CanaryMetrics {
        total_requests: 1_000,
        failed_requests: 120, // 12% error rate > 1% threshold
        p99_latency_ms: 120,
    };

    let step2 = FleetReconciler::reconcile_step(
        &mut registry,
        &desired,
        14,
        Some(&degraded_metrics),
        &thresholds,
    );

    match step2 {
        FleetRolloutStatus::AbortedRollback {
            reason,
            rollback_generation,
        } => {
            assert_eq!(rollback_generation, gen_stable);
            assert!(reason.contains("breached thresholds"));
        }
        other => panic!("Expected AbortedRollback, got {:?}", other),
    }

    // Verify all nodes are safely back on gen_stable!
    let all_stable = registry
        .healthy_nodes()
        .iter()
        .all(|n| n.active_generation == gen_stable);
    assert!(all_stable);
}

#[test]
fn test_monotonic_fencing_stale_rollout_rejection() {
    let mut registry = NodeRegistry::new();
    let gen_target = GenerationId::new();
    let gen_base = GenerationId::new();

    let desired = DesiredFleetState {
        target_generation: gen_target,
        target_sequence: 20,
        baseline_generation: gen_base,
        canary_percentage: 20,
    };
    let thresholds = CanaryThresholds::default();

    // Current sequence is 20: desired is not ahead (20 <= 20)
    let res = FleetReconciler::reconcile_step(&mut registry, &desired, 20, None, &thresholds);

    assert_eq!(
        res,
        FleetRolloutStatus::RejectedStaleSequence {
            desired_seq: 20,
            current_seq: 20,
        }
    );
}
