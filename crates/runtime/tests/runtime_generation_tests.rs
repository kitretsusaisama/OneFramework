//! Integration tests for Durable Runtime Generation Lifecycle and Authoritative Commit Point (Gate P15-GEN).

use runtime::generation::{
    DurableGenerationCoordinator, Generation, GenerationError, GenerationState,
};

#[test]
fn test_generation_staging_and_authoritative_commit() {
    let coordinator = DurableGenerationCoordinator::new("Initial Boot Generation", 1000);

    // Initial state: Gen 1 is Active
    let initial_commit = coordinator.get_authoritative_commit();
    assert_eq!(initial_commit.sequence, 1);
    assert_eq!(initial_commit.fencing_token, 1);
    assert_eq!(
        coordinator.get_state(initial_commit.active_generation_id),
        Some(GenerationState::Active)
    );

    // 1. Stage Gen 2
    let gen2 = Generation::new(2, "Release v1.1.0");
    let gen2_id = gen2.id;
    coordinator
        .stage_candidate(gen2)
        .expect("staging candidate should succeed");
    assert_eq!(
        coordinator.get_state(gen2_id),
        Some(GenerationState::Staged)
    );

    // 2. Commit Gen 2 under monotonic fencing token = 2 (> 1)
    let lease = coordinator
        .commit_activation(gen2_id, 2, 2000)
        .expect("activation commit should succeed");
    assert_eq!(lease.generation().generation.id, gen2_id);
    assert_eq!(lease.sequence(), 2);

    // Verify authoritative commit point updated
    let updated_commit = coordinator.get_authoritative_commit();
    assert_eq!(updated_commit.active_generation_id, gen2_id);
    assert_eq!(updated_commit.sequence, 2);
    assert_eq!(updated_commit.fencing_token, 2);

    // Verify states: Gen 2 is Active, Gen 1 is Draining
    assert_eq!(
        coordinator.get_state(gen2_id),
        Some(GenerationState::Active)
    );
    assert_eq!(
        coordinator.get_state(initial_commit.active_generation_id),
        Some(GenerationState::Draining)
    );

    // 3. Retire Gen 1
    coordinator
        .retire_generation(initial_commit.active_generation_id)
        .expect("retiring draining generation should succeed");
    assert_eq!(
        coordinator.get_state(initial_commit.active_generation_id),
        Some(GenerationState::Retired)
    );
}

#[test]
fn test_stale_controller_fencing_violation_rejected() {
    let coordinator = DurableGenerationCoordinator::new("Active Gen 1", 1000);

    // Commit Gen 2 with token 10
    let gen2 = Generation::new(2, "Gen 2");
    let gen2_id = gen2.id;
    coordinator.stage_candidate(gen2).unwrap();
    coordinator.commit_activation(gen2_id, 10, 2000).unwrap();

    // Stage Gen 3
    let gen3 = Generation::new(3, "Gen 3");
    let gen3_id = gen3.id;
    coordinator.stage_candidate(gen3).unwrap();

    // A stale/zombie controller presents token 5 (<= 10) -> Rejected fail-closed!
    let err = coordinator
        .commit_activation(gen3_id, 5, 3000)
        .expect_err("stale fencing token must be rejected");

    assert_eq!(
        err,
        GenerationError::FencingViolation {
            presented_token: 5,
            current_token: 10,
        }
    );

    // Current authoritative commit point must NOT have changed
    let commit = coordinator.get_authoritative_commit();
    assert_eq!(commit.active_generation_id, gen2_id);
    assert_eq!(commit.fencing_token, 10);
}

#[test]
fn test_stale_sequence_candidate_rejected() {
    let coordinator = DurableGenerationCoordinator::new("Active Gen 5", 1000);
    let gen5 = Generation::new(5, "Gen 5");
    let gen5_id = gen5.id;
    coordinator.stage_candidate(gen5).unwrap();
    coordinator.commit_activation(gen5_id, 2, 1000).unwrap();

    // Candidate with sequence 3 (< 5) is rejected
    let stale_gen = Generation::new(3, "Old Gen");
    let err = coordinator
        .stage_candidate(stale_gen)
        .expect_err("stale sequence must be rejected");

    assert_eq!(
        err,
        GenerationError::StaleSequence {
            candidate_seq: 3,
            active_seq: 5,
        }
    );
}

#[test]
fn test_emergency_rollback_path() {
    let coordinator = DurableGenerationCoordinator::new("Active Gen 1", 1000);
    let gen2 = Generation::new(2, "Faulty Gen 2");
    let gen2_id = gen2.id;
    coordinator.stage_candidate(gen2).unwrap();
    coordinator.commit_activation(gen2_id, 2, 2000).unwrap();

    // Emergency rollback to known good generation under higher fencing token = 3
    let rollback_target = Generation::new(1, "Recovered Gen 1");
    let target_id = rollback_target.id;
    let lease = coordinator
        .rollback_to(rollback_target, 3, 3000)
        .expect("emergency rollback should succeed");

    assert_eq!(lease.sequence(), 3);
    let rollback_id = lease.generation().generation.id;
    assert_ne!(
        rollback_id, target_id,
        "rollback publishes a fresh generation identity"
    );
    assert_eq!(
        coordinator.get_state(gen2_id),
        Some(GenerationState::Draining)
    );
    assert_eq!(
        coordinator.get_state(rollback_id),
        Some(GenerationState::Active)
    );

    let commit = coordinator.get_authoritative_commit();
    assert_eq!(commit.active_generation_id, rollback_id);
    assert_eq!(commit.fencing_token, 3);
}
