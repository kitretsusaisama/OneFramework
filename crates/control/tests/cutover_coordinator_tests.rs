//! Verification test for Generation Cutover Coordination & Drain (GEN-001 / GEN-002).

use control::activation::{CutoverCoordinator, CutoverState};
use kernel::identity::GenerationId;
use std::time::Duration;

#[test]
fn test_cutover_coordinator_lifecycle() {
    let gen_1 = GenerationId::new();
    let gen_2 = GenerationId::new();
    let mut coordinator = CutoverCoordinator::new(gen_1, Duration::from_millis(500));

    assert_eq!(coordinator.state, CutoverState::Idle);
    assert_eq!(coordinator.active_generation, gen_1);
    assert!(!coordinator.is_draining());
    assert!(!coordinator.is_complete());

    // 1. Begin cutover to gen 2
    coordinator.begin_cutover(gen_2).expect("begin cutover");
    assert_eq!(coordinator.state, CutoverState::DrainingOldGeneration);
    assert!(coordinator.is_draining());
    assert_eq!(coordinator.next_generation, Some(gen_2));

    // 2. In-flight leases still active (e.g. 5 remaining, elapsed 50ms < 500ms)
    let advanced = coordinator.drain_tick(5, Duration::from_millis(50));
    assert!(!advanced);
    assert_eq!(coordinator.state, CutoverState::DrainingOldGeneration);

    // 3. Leases drain to 0
    let advanced = coordinator.drain_tick(0, Duration::from_millis(100));
    assert!(advanced);
    assert_eq!(coordinator.state, CutoverState::RoutingToNewGeneration);

    // 4. Finalize promotion
    coordinator.finalize().expect("finalize after zero leases");
    assert_eq!(coordinator.state, CutoverState::Complete);
    assert_eq!(coordinator.active_generation, gen_2);
    assert!(coordinator.is_complete());
}

#[test]
fn test_cutover_timeout_fails_closed_with_live_leases() {
    let gen_1 = GenerationId::new();
    let gen_2 = GenerationId::new();
    let mut coordinator = CutoverCoordinator::new(gen_1, Duration::from_millis(200));

    coordinator.begin_cutover(gen_2).expect("begin cutover");

    // Ten live leases at the deadline must fail the cutover, not promote.
    let advanced = coordinator.drain_tick(10, Duration::from_millis(250));
    assert!(!advanced);
    assert_eq!(coordinator.state, CutoverState::Failed);
    assert_eq!(coordinator.active_generation, gen_1);
    assert_eq!(coordinator.next_generation, Some(gen_2));
    assert!(coordinator.finalize().is_err());
    assert_eq!(coordinator.active_generation, gen_1);
}

#[test]
fn finalize_before_zero_lease_transition_is_rejected() {
    let gen_1 = GenerationId::new();
    let gen_2 = GenerationId::new();
    let mut coordinator = CutoverCoordinator::new(gen_1, Duration::from_millis(200));
    coordinator.begin_cutover(gen_2).expect("begin cutover");

    assert!(coordinator.finalize().is_err());
    assert_eq!(coordinator.active_generation, gen_1);
    assert_eq!(coordinator.state, CutoverState::DrainingOldGeneration);
}
