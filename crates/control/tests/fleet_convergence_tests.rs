//! Verification test for Fleet Generation Convergence and Canary Rollout (FLEET-001 / FENCE-001).

use control::fencing::{FencingError, FencingToken, StaleWriterGuard};
use control::fleet::{FleetNode, GenerationConvergence, NodeRegistry};
use control::rollout::{CanaryEvaluator, CanaryMetrics, CanaryThresholds, RollbackTrigger};
use kernel::identity::GenerationId;

#[test]
fn test_fleet_generation_convergence_full_and_partial() {
    let mut registry = NodeRegistry::new();
    let old_gen = GenerationId::new();
    let target_gen = GenerationId::new();

    registry.register(FleetNode {
        node_id: "node-1".to_string(),
        address: "10.0.0.1:8080".to_string(),
        active_generation: old_gen,
        is_healthy: true,
    });
    registry.register(FleetNode {
        node_id: "node-2".to_string(),
        address: "10.0.0.2:8080".to_string(),
        active_generation: old_gen,
        is_healthy: true,
    });
    registry.register(FleetNode {
        node_id: "node-3".to_string(),
        address: "10.0.0.3:8080".to_string(),
        active_generation: old_gen,
        is_healthy: true,
    });

    // 0 / 3 converged
    let status_0 = GenerationConvergence::check(&registry, target_gen);
    assert_eq!(status_0.total_healthy_nodes, 3);
    assert_eq!(status_0.converged_nodes, 0);
    assert!(!status_0.is_fully_converged);

    // Node 1 converges -> 1 / 3
    registry.update_generation("node-1", target_gen);
    let status_1 = GenerationConvergence::check(&registry, target_gen);
    assert_eq!(status_1.converged_nodes, 1);
    assert!(!status_1.is_fully_converged);

    // Node 2 converges -> 2 / 3
    registry.update_generation("node-2", target_gen);
    let status_2 = GenerationConvergence::check(&registry, target_gen);
    assert_eq!(status_2.converged_nodes, 2);
    assert!(!status_2.is_fully_converged);

    // Node 3 converges -> 3 / 3 (Full convergence!)
    registry.update_generation("node-3", target_gen);
    let status_3 = GenerationConvergence::check(&registry, target_gen);
    assert_eq!(status_3.converged_nodes, 3);
    assert!(status_3.is_fully_converged);
}

#[test]
fn test_canary_evaluator_health_and_rollback() {
    let thresholds = CanaryThresholds {
        max_error_rate: 0.02, // 2% maximum
        max_p99_latency_ms: 250,
    };

    // 1. Healthy canary traffic (0.5% errors, 120ms p99)
    let healthy_metrics = CanaryMetrics {
        total_requests: 10_000,
        failed_requests: 50,
        p99_latency_ms: 120,
    };
    assert!(CanaryEvaluator::is_healthy(&healthy_metrics, &thresholds));

    // 2. Unhealthy canary traffic (5% errors > 2%)
    let degraded_metrics = CanaryMetrics {
        total_requests: 10_000,
        failed_requests: 500,
        p99_latency_ms: 150,
    };
    assert!(!CanaryEvaluator::is_healthy(&degraded_metrics, &thresholds));

    // Unhealthy metrics construct a RollbackTrigger
    let target_gen = GenerationId::new();
    let stable_gen = GenerationId::new();
    let rollback = RollbackTrigger::new(
        target_gen,
        stable_gen,
        format!(
            "Error rate {:.2}% exceeded threshold 2.0%",
            degraded_metrics.error_rate() * 100.0
        ),
    );

    assert_eq!(rollback.target_generation, target_gen);
    assert_eq!(rollback.previous_stable_generation, stable_gen);
    assert!(rollback.reason.contains("exceeded threshold"));

    // 3. Unhealthy canary traffic due to latency (400ms > 250ms)
    let slow_metrics = CanaryMetrics {
        total_requests: 10_000,
        failed_requests: 10,
        p99_latency_ms: 400,
    };
    assert!(!CanaryEvaluator::is_healthy(&slow_metrics, &thresholds));
}

#[test]
fn test_fencing_token_rejects_outdated_coordinator_writes() {
    let mut guard = StaleWriterGuard::new(FencingToken::new(200));

    // Valid lease owner with epoch 201
    assert!(guard.validate_and_advance(FencingToken::new(201)).is_ok());

    // Deposed primary attempting epoch 199 write
    let err = guard
        .validate_and_advance(FencingToken::new(199))
        .unwrap_err();
    assert_eq!(
        err,
        FencingError::StaleWriter {
            token_epoch: 199,
            current_epoch: 201,
        }
    );
}
