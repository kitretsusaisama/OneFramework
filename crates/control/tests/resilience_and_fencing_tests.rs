//! P7.1 Enterprise Resilience, Consistency Boundaries, and Fencing Invariants.
//!
//! Verifies:
//! 1. Monotonic epoch fencing tokens reject zombie coordinator split-brain attempts.
//! 2. Crash during multi-step activation recovers deterministically without corruption.
//! 3. Worker lease expiration prevents late writes from overwriting newer worker mutations.

use control::activation::{DurableActivationJournal, JournalStatus};
use control::fencing::{FencingError, FencingToken, StaleWriterGuard};
use kernel::identity::GenerationId;

#[test]
fn test_p71_monotonic_fencing_split_brain_partition() {
    let baseline_gen = GenerationId::new();
    let initial_token = FencingToken::new(100);
    let mut journal = DurableActivationJournal::new(baseline_gen, initial_token, 1_000);

    // Initial state: baseline is active under token 100
    assert_eq!(journal.active_generation(), baseline_gen);

    // 1. Coordinator A stages candidate G2 under token 101
    let gen_2a = GenerationId::new();
    let token_101 = FencingToken::new(101);
    journal
        .stage_candidate(gen_2a, 2, token_101, 1_050)
        .expect("Coordinator A stage must succeed");

    // 2. Network partition: Coordinator A is partitioned away.
    // Coordinator B is elected as the new leader and acquires fencing token 102.
    let gen_2b = GenerationId::new();
    let token_102 = FencingToken::new(102);

    // Coordinator B stages and commits candidate G2b under token 102
    journal
        .stage_candidate(gen_2b, 2, token_102, 1_100)
        .expect("Coordinator B stage must succeed");
    journal
        .commit_activation(gen_2b, token_102)
        .expect("Coordinator B commit must succeed");

    // Verified: Gen 2b is now the committed active generation
    assert_eq!(journal.active_generation(), gen_2b);
    assert_eq!(
        journal.generation_status(&gen_2b),
        Some(JournalStatus::Committed)
    );

    // 3. Partition heals: Zombie Coordinator A returns and tries to commit G2a using stale token 101
    let zombie_commit_res = journal.commit_activation(gen_2a, token_101);

    // INVARIANT: Stale coordinator write MUST fail closed with FencingError
    assert!(
        zombie_commit_res.is_err(),
        "Zombie coordinator commit with stale fencing token must be refused"
    );
    let err_str = zombie_commit_res.unwrap_err().to_string();
    assert!(
        err_str.contains("Stale writer rejected"),
        "Error message must indicate stale writer rejection: {err_str}"
    );

    // INVARIANT: Active generation MUST remain G2b; G2a must never become active
    assert_eq!(
        journal.active_generation(),
        gen_2b,
        "Active generation must not be overwritten by zombie coordinator"
    );
}

#[test]
fn test_p71_crash_during_multi_step_activation() {
    let baseline_gen = GenerationId::new();
    let token_1 = FencingToken::new(10);
    let mut journal = DurableActivationJournal::new(baseline_gen, token_1, 1_000);

    // Coordinator stages candidate G2 under token 11
    let candidate_gen = GenerationId::new();
    let token_2 = FencingToken::new(11);
    journal
        .stage_candidate(candidate_gen, 2, token_2, 1_100)
        .expect("Stage must succeed");

    // Assert staged state
    assert_eq!(
        journal.generation_status(&candidate_gen),
        Some(JournalStatus::Staged)
    );
    assert_eq!(journal.active_generation(), baseline_gen);

    // SIMULATE CRASH: Process dies before commit_activation!
    // System reboots and invokes recover_from_crash
    let active_recovered = journal.recover_from_crash();

    // INVARIANT: Uncommitted candidate is rolled back; baseline remains active
    assert_eq!(
        active_recovered, baseline_gen,
        "System must safely recover to baseline generation"
    );
    assert_eq!(
        journal.generation_status(&candidate_gen),
        Some(JournalStatus::RolledBack),
        "Uncommitted candidate must be marked RolledBack"
    );
    assert_eq!(
        journal.generation_status(&baseline_gen),
        Some(JournalStatus::Committed)
    );
}

#[test]
fn test_p71_worker_lease_expiration_and_fencing_token_immunity() {
    let initial_token = FencingToken::new(1);
    let mut guard = StaleWriterGuard::new(initial_token);

    // Worker 1 acquires token 2
    let worker_1_token = FencingToken::new(2);
    assert!(guard.validate_and_advance(worker_1_token).is_ok());
    assert_eq!(guard.current_token(), worker_1_token);

    // Worker 2 acquires token 3 (e.g. Worker 1 lease expired or timed out)
    let worker_2_token = FencingToken::new(3);
    assert!(guard.validate_and_advance(worker_2_token).is_ok());
    assert_eq!(guard.current_token(), worker_2_token);

    // Worker 1 wakes up after delay and attempts to write with stale token 2
    let late_write = guard.validate_and_advance(worker_1_token);
    assert!(
        late_write.is_err(),
        "Late write with expired/stale fencing token must be refused"
    );
    assert_eq!(
        late_write.unwrap_err(),
        FencingError::StaleWriter {
            token_epoch: 2,
            current_epoch: 3,
        }
    );

    // Current token remains Worker 2's token
    assert_eq!(guard.current_token(), worker_2_token);
}
