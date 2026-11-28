//! Integration tests for DurableActivationJournal & Crash Recovery (P5.6 / Release Blocker 3).

use control::activation::{DurableActivationJournal, JournalStatus};
use control::fencing::FencingToken;
use kernel::identity::GenerationId;

#[test]
fn test_release_blocker_3_crash_recovery_uncommitted_candidate_rolls_back() {
    let baseline_id = GenerationId::new();
    let token_1 = FencingToken::new(10);
    let mut journal = DurableActivationJournal::new(baseline_id, token_1, 1_000);

    assert_eq!(journal.active_generation(), baseline_id);

    // 1. Stage Candidate Gen 2 with newer token 11
    let candidate_2 = GenerationId::new();
    let token_2 = FencingToken::new(11);
    journal
        .stage_candidate(candidate_2, 2, token_2, 1_100)
        .expect("Stage must succeed");

    assert_eq!(
        journal.generation_status(&candidate_2),
        Some(JournalStatus::Staged)
    );
    // Baseline is still active before commit
    assert_eq!(journal.active_generation(), baseline_id);

    // 2. SIMULATE SUDDEN PROCESS CRASH: Process dies before commit_activation is called!
    // A fresh process instance boots up and reconciles journal state from durable disk
    let active_after_crash = journal.recover_from_crash();

    // 3. VERIFY CRASH INVARIANT: Candidate 2 must be marked RolledBack; Baseline 1 is cleanly active
    assert_eq!(
        active_after_crash, baseline_id,
        "Must fall back to baseline generation"
    );
    assert_eq!(
        journal.generation_status(&candidate_2),
        Some(JournalStatus::RolledBack)
    );
    assert_eq!(
        journal.generation_status(&baseline_id),
        Some(JournalStatus::Committed)
    );
}

#[test]
fn test_release_blocker_3_crash_recovery_committed_candidate_restores_active() {
    let baseline_id = GenerationId::new();
    let token_1 = FencingToken::new(20);
    let mut journal = DurableActivationJournal::new(baseline_id, token_1, 2_000);

    // 1. Stage and Commit Candidate Gen 2
    let candidate_2 = GenerationId::new();
    let token_2 = FencingToken::new(21);
    journal
        .stage_candidate(candidate_2, 2, token_2, 2_100)
        .unwrap();
    journal.commit_activation(candidate_2, token_2).unwrap();

    assert_eq!(
        journal.generation_status(&candidate_2),
        Some(JournalStatus::Committed)
    );
    assert_eq!(journal.active_generation(), candidate_2);

    // 2. SIMULATE PROCESS CRASH immediately after durable commit
    let active_after_crash = journal.recover_from_crash();

    // 3. VERIFY CRASH INVARIANT: Gen 2 is recognized as the committed active generation
    assert_eq!(
        active_after_crash, candidate_2,
        "Committed generation must be restored as active"
    );
    assert_eq!(
        journal.generation_status(&candidate_2),
        Some(JournalStatus::Committed)
    );
}

#[test]
fn test_fencing_rejects_stale_coordinator_after_crash() {
    let baseline_id = GenerationId::new();
    let token_1 = FencingToken::new(30);
    let mut journal = DurableActivationJournal::new(baseline_id, token_1, 3_000);

    // Advance to epoch 35
    let gen_2 = GenerationId::new();
    let token_2 = FencingToken::new(35);
    journal.stage_candidate(gen_2, 2, token_2, 3_100).unwrap();

    // A stale coordinator from a delayed node with token epoch 32 attempts to stage another candidate
    let gen_stale = GenerationId::new();
    let token_stale = FencingToken::new(32);
    let err = journal.stage_candidate(gen_stale, 3, token_stale, 3_200);

    assert!(
        err.is_err(),
        "Stale writer must be rejected by fencing guard"
    );
    assert!(err
        .unwrap_err()
        .to_string()
        .contains("Stale writer rejected"));
}
