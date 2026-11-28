//! Adversarial fleet disaster injection and split-brain recovery tests (P15.9).

use control::activation::DurableActivationJournal;
use control::fencing::{FencingError, FencingToken, StaleWriterGuard};
use control::fleet::{
    DesiredFleetState, FleetNode, FleetReconciler, FleetRolloutStatus, NodeRegistry,
};
use control::rollout::{CanaryMetrics, CanaryThresholds};
use kernel::identity::GenerationId;

/// Disaster Scenario 1: Split-Brain / Zombie Controller Partition.
/// Partitioned former leader attempts to commit generation after new leader took over.
#[test]
fn test_disaster_split_brain_zombie_leader_exclusion() {
    let baseline_gen = GenerationId::new();
    let initial_token = FencingToken::new(100);
    let mut journal = DurableActivationJournal::new(baseline_gen, initial_token, 1_000);

    // Leader A stages candidate G101
    let gen_101 = GenerationId::new();
    journal
        .stage_candidate(gen_101, 101, FencingToken::new(101), 1_050)
        .expect("Leader A stage should succeed");

    // Network partition occurs: Leader B is elected with token 102 and commits generation G102
    let gen_102 = GenerationId::new();
    journal
        .stage_candidate(gen_102, 102, FencingToken::new(102), 1_100)
        .expect("Leader B stage should succeed");
    journal
        .commit_activation(gen_102, FencingToken::new(102))
        .expect("Leader B commit should succeed");

    assert_eq!(journal.active_generation(), gen_102);

    // Zombie Leader A awakens from network partition and attempts to commit G101 with stale token 101.
    // Invariant: The activation journal MUST reject stale token 101 fail-closed!
    let zombie_commit = journal.commit_activation(gen_101, FencingToken::new(101));
    assert!(zombie_commit.is_err());
    let err_msg = zombie_commit.unwrap_err().to_string();
    assert!(
        err_msg.contains("Stale writer rejected"),
        "Expected stale writer rejection, got: {}",
        err_msg
    );

    // Active generation remains G102 without corruption
    assert_eq!(journal.active_generation(), gen_102);
}

/// Disaster Scenario 2: Node crash and latency storm during canary cutover.
/// Telemetry spikes to 18% error rate, triggering instant failback to baseline.
#[test]
fn test_disaster_canary_storm_and_failback() {
    let mut registry = NodeRegistry::new();
    let baseline = GenerationId::new();
    let candidate = GenerationId::new();

    // 8 fleet nodes
    for i in 1..=8 {
        registry.register(FleetNode {
            node_id: format!("fleet-node-{:02}", i),
            address: format!("10.1.0.{}", i),
            active_generation: baseline,
            is_healthy: true,
        });
    }

    let desired = DesiredFleetState {
        target_generation: candidate,
        target_sequence: 50,
        baseline_generation: baseline,
        canary_percentage: 25, // 2 nodes
    };
    let thresholds = CanaryThresholds::default();

    // Initial step: 2 canary nodes updated
    let step1 = FleetReconciler::reconcile_step(&mut registry, &desired, 49, None, &thresholds);
    assert!(matches!(step1, FleetRolloutStatus::CanaryActive { .. }));

    // Severe infrastructure failure: error rate reaches 22%
    let disaster_metrics = CanaryMetrics {
        total_requests: 5_000,
        failed_requests: 1_100, // 22% error rate > 1% limit
        p99_latency_ms: 850,    // 850ms > 500ms limit
    };

    let step2 = FleetReconciler::reconcile_step(
        &mut registry,
        &desired,
        49,
        Some(&disaster_metrics),
        &thresholds,
    );

    match step2 {
        FleetRolloutStatus::AbortedRollback {
            reason,
            rollback_generation,
        } => {
            assert_eq!(rollback_generation, baseline);
            assert!(reason.contains("breached thresholds"));
        }
        other => panic!("Expected AbortedRollback, got {:?}", other),
    }

    // All nodes must be safely reverted to baseline
    for node in registry.healthy_nodes() {
        assert_eq!(node.active_generation, baseline);
    }
}

/// Disaster Scenario 3: Stale writer race on fleet guard.
#[test]
fn test_disaster_concurrent_stale_writer_race() {
    let mut guard = StaleWriterGuard::new(FencingToken::new(200));

    // Writer 1 advances to epoch 201
    assert!(guard.validate_and_advance(FencingToken::new(201)).is_ok());

    // Delayed Writer 2 from old epoch 199 tries to execute
    assert_eq!(
        guard.validate_and_advance(FencingToken::new(199)),
        Err(FencingError::StaleWriter {
            token_epoch: 199,
            current_epoch: 201,
        })
    );

    // Delayed Writer 3 from same epoch 201 tries to execute (non-monotonic re-execution rejected)
    assert_eq!(
        guard.validate_and_advance(FencingToken::new(201)),
        Err(FencingError::StaleWriter {
            token_epoch: 201,
            current_epoch: 201,
        })
    );
}
