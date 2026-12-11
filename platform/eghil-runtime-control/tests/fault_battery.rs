//! P3.1.6 / P3.1.7: 16-case activation fault battery & rollout property tests.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use eghil_foundation::{AuthorizationRevision, FeatureRevision};
use eghil_runtime_control::{
    ActivationError, Activator, Candidate, CandidateError, CheckKind, ControlEpoch, Journal,
    JournalError, RiskLevel, RolloutState, ValidationCheck, ValidationReport,
    ACTIVATION_JOURNAL_PATH, REQUIRED_CHECKS,
};
use eghil_runtime_data_plane::{
    ConfigRevision, Generation, ModulePins, RouteRevision, RuntimeSnapshot, SnapshotError,
};

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("eghil-p3-fault-{name}"));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn snap(gen: u64) -> RuntimeSnapshot {
    let hex = format!("{:0>2x}", gen).repeat(32);
    RuntimeSnapshot::new(
        Generation::new(gen),
        RouteRevision {
            manifests_hash: hex.clone(),
            artifact_digest: hex.clone(),
        },
        ConfigRevision {
            version: gen,
            hash: hex,
        },
        FeatureRevision(gen),
        AuthorizationRevision(gen),
        ModulePins::default(),
    )
}

fn std_candidate(gen: u64, epoch: ControlEpoch) -> Candidate {
    Candidate::prepare(
        snap(gen),
        epoch,
        RiskLevel::Standard,
        ValidationReport::all_passing(),
        None,
    )
    .expect("valid standard candidate")
}

fn boot_at(dir: &Path, gen: u64, epoch: ControlEpoch) -> Activator {
    Activator::boot(dir, Arc::new(snap(gen)), epoch, format!("proc-{gen}")).expect("boot")
}

#[test]
fn fault_01_stale_generation_is_rejected_and_active_unchanged() {
    let dir = scratch_dir("f01");
    let mut act = boot_at(&dir, 1, ControlEpoch::FIRST);
    let boot_token = act.readiness_token().unwrap();
    act.mark_converged(&boot_token).unwrap();
    act.activate(&std_candidate(2, ControlEpoch::FIRST))
        .unwrap();
    let readiness = act.readiness_token().unwrap();
    act.mark_converged(&readiness).unwrap();
    let err = act
        .activate(&std_candidate(1, ControlEpoch::FIRST))
        .unwrap_err();
    assert!(matches!(err, ActivationError::Publish(_)));
    assert_eq!(act.generation(), Generation::new(2));
}

#[test]
fn fault_02_duplicate_generation_is_rejected() {
    let dir = scratch_dir("f02");
    let mut act = boot_at(&dir, 1, ControlEpoch::FIRST);
    let boot_token = act.readiness_token().unwrap();
    act.mark_converged(&boot_token).unwrap();
    act.activate(&std_candidate(2, ControlEpoch::FIRST))
        .unwrap();
    let readiness = act.readiness_token().unwrap();
    act.mark_converged(&readiness).unwrap();
    let err = act
        .activate(&std_candidate(2, ControlEpoch::FIRST))
        .unwrap_err();
    assert!(matches!(err, ActivationError::Publish(_)));
    assert_eq!(act.generation(), Generation::new(2));
}

#[test]
fn fault_03_stale_epoch_rejected_even_if_generation_advances() {
    let dir = scratch_dir("f03");
    let mut act = boot_at(&dir, 1, ControlEpoch::FIRST);
    let boot_token = act.readiness_token().unwrap();
    act.mark_converged(&boot_token).unwrap();
    let stale = std_candidate(2, ControlEpoch::FIRST);
    let new_epoch = act.bump_epoch().unwrap();
    assert_eq!(new_epoch, ControlEpoch::new(2));
    let err = act.activate(&stale).unwrap_err();
    assert!(matches!(err, ActivationError::Epoch { .. }));
    assert_eq!(act.generation(), Generation::FIRST);
}

#[test]
fn fault_04_high_risk_without_approval_is_rejected() {
    let dir = scratch_dir("f04");
    let mut act = boot_at(&dir, 1, ControlEpoch::FIRST);
    let boot_token = act.readiness_token().unwrap();
    act.mark_converged(&boot_token).unwrap();
    let cand = Candidate::prepare(
        snap(2),
        ControlEpoch::FIRST,
        RiskLevel::High,
        ValidationReport::all_passing(),
        None,
    )
    .unwrap();
    let err = act.activate(&cand).unwrap_err();
    assert!(matches!(err, ActivationError::Unapproved { .. }));
    assert_eq!(act.generation(), Generation::FIRST);
}

#[test]
fn fault_05_high_risk_with_approval_succeeds() {
    let dir = scratch_dir("f05");
    let mut act = boot_at(&dir, 1, ControlEpoch::FIRST);
    let boot_token = act.readiness_token().unwrap();
    act.mark_converged(&boot_token).unwrap();
    let cand = Candidate::prepare(
        snap(2),
        ControlEpoch::FIRST,
        RiskLevel::High,
        ValidationReport::all_passing(),
        Some(9_999_999),
    )
    .unwrap()
    .with_approval("ops-lead");
    assert_eq!(act.activate(&cand).unwrap(), Generation::new(2));
    assert_eq!(act.status().high_risk_deadline_ms, Some(9_999_999));
}

#[test]
fn fault_06_incomplete_validation_report_refused_at_prepare() {
    let checks: Vec<ValidationCheck> = REQUIRED_CHECKS
        .iter()
        .skip(1)
        .map(|&kind| ValidationCheck {
            kind,
            passed: true,
            detail: None,
        })
        .collect();
    let err = Candidate::prepare(
        snap(2),
        ControlEpoch::FIRST,
        RiskLevel::Standard,
        ValidationReport::new(checks),
        None,
    )
    .unwrap_err();
    assert!(matches!(err, CandidateError::MissingCheck(_)));
}

#[test]
fn fault_07_failed_validation_check_refused_at_prepare() {
    let checks: Vec<ValidationCheck> = REQUIRED_CHECKS
        .iter()
        .map(|&kind| {
            if kind == CheckKind::Routes {
                ValidationCheck {
                    kind,
                    passed: false,
                    detail: Some("conflict".to_string()),
                }
            } else {
                ValidationCheck {
                    kind,
                    passed: true,
                    detail: None,
                }
            }
        })
        .collect();
    let err = Candidate::prepare(
        snap(2),
        ControlEpoch::FIRST,
        RiskLevel::Standard,
        ValidationReport::new(checks),
        None,
    )
    .unwrap_err();
    assert!(matches!(err, CandidateError::Failed { .. }));
}

#[test]
fn fault_08_generation_zero_refused_at_boot_and_prepare() {
    let dir = scratch_dir("f08");
    let err = Activator::boot(&dir, Arc::new(snap(0)), ControlEpoch::FIRST, "proc-0").unwrap_err();
    assert!(
        err.to_string().contains("generation 0") || err.to_string().contains("unpublished"),
        "unexpected error: {err:?}"
    );

    let err2 = Candidate::prepare(
        snap(0),
        ControlEpoch::FIRST,
        RiskLevel::Standard,
        ValidationReport::all_passing(),
        None,
    )
    .unwrap_err();
    assert!(matches!(
        err2,
        CandidateError::Snapshot(SnapshotError::Invalid(_))
    ));
}

#[test]
fn fault_09_empty_revision_digest_refused() {
    let mut s = snap(2);
    s.config.hash.clear();
    let err = Candidate::prepare(
        s,
        ControlEpoch::FIRST,
        RiskLevel::Standard,
        ValidationReport::all_passing(),
        None,
    )
    .unwrap_err();
    assert!(matches!(
        err,
        CandidateError::Snapshot(SnapshotError::Invalid(_))
    ));
}

#[test]
fn fault_10_unsupported_snapshot_schema_refused() {
    let mut s = snap(2);
    s.schema = "eghil.runtime-snapshot/99".to_string();
    assert!(matches!(
        s.validate(),
        Err(SnapshotError::UnsupportedSchema { .. })
    ));
}

#[test]
fn fault_11_torn_final_journal_line_discarded_cleanly() {
    let dir = scratch_dir("f11");
    let _act = boot_at(&dir, 1, ControlEpoch::FIRST);
    let journal_path = dir.join(ACTIVATION_JOURNAL_PATH);
    let mut content = fs::read_to_string(&journal_path).unwrap();
    content.push_str("{\"schema\":\"eghil.activation-journal/1\",\"event\":\"prepared\"");
    fs::write(&journal_path, content).unwrap();

    let log = Journal::at(journal_path).read().unwrap();
    assert!(log.discarded_tail.is_some());
    assert_eq!(log.records.len(), 1);
}

#[test]
fn fault_12_corrupt_mid_file_journal_line_fails_closed() {
    let dir = scratch_dir("f12");
    let journal_path = dir.join(ACTIVATION_JOURNAL_PATH);
    fs::create_dir_all(journal_path.parent().unwrap()).unwrap();
    fs::write(
        &journal_path,
        "not-json\n{\"schema\":\"eghil.activation-journal/1\"}\n",
    )
    .unwrap();

    let err = Journal::at(journal_path).read().unwrap_err();
    assert!(matches!(err, JournalError::Corrupt { line: 1, .. }));
}

#[test]
fn fault_13_boot_mismatch_against_activated_journal_fails_closed() {
    let dir = scratch_dir("f13");
    let mut act = boot_at(&dir, 1, ControlEpoch::FIRST);
    let boot_token = act.readiness_token().unwrap();
    act.mark_converged(&boot_token).unwrap();
    act.activate(&std_candidate(2, ControlEpoch::FIRST))
        .unwrap();
    drop(act);

    let err =
        Activator::boot(&dir, Arc::new(snap(1)), ControlEpoch::FIRST, "proc-restart").unwrap_err();
    assert!(matches!(err, ActivationError::BootMismatch { .. }));
}

#[test]
fn fault_14_boot_epoch_lower_than_durable_epoch_fails_closed() {
    let dir = scratch_dir("f14");
    let mut act = boot_at(&dir, 1, ControlEpoch::FIRST);
    // `bump_epoch` refuses while a generation is still awaiting readiness --
    // that refusal is a separate, correct invariant (`ReadinessPending`,
    // fault_14b). This fixture is about the *durable* epoch floor surviving a
    // restart, so it has to converge first and then raise the epoch, otherwise
    // it never reaches the record it means to test.
    let boot_token = act.readiness_token().expect("boot readiness token");
    act.mark_converged(&boot_token).expect("boot ready");
    act.bump_epoch().unwrap();
    drop(act);

    let err =
        Activator::boot(&dir, Arc::new(snap(1)), ControlEpoch::FIRST, "proc-restart").unwrap_err();
    assert!(matches!(err, ActivationError::Epoch { .. }));
}

#[test]
fn fault_14b_epoch_raise_is_refused_while_readiness_is_pending() {
    // The other half of fault_14: raising the fencing epoch out from under a
    // generation that has not converged must be refused, not silently applied.
    let dir = scratch_dir("f14b");
    let mut act = boot_at(&dir, 1, ControlEpoch::FIRST);
    let error = act.bump_epoch().expect_err("readiness is pending");
    assert!(matches!(error, ActivationError::ReadinessPending { .. }));
}

#[test]
fn fault_15_prepared_only_record_is_never_replayed_as_active() {
    let dir = scratch_dir("f15");
    let mut act = boot_at(&dir, 1, ControlEpoch::FIRST);
    // A `prepared` record is only legal *after* the active generation converged
    // (`JournalMachine::apply`). Appending it to a non-converged cold boot is an
    // illegal journal that the validator rejects outright -- which is a
    // different invariant (fault_15b). This fixture is about a legal journal
    // whose `prepared` intent was never followed by `activated`, so converge
    // first, then append the intent.
    let boot_token = act.readiness_token().expect("boot readiness token");
    act.mark_converged(&boot_token).expect("boot ready");
    drop(act);
    let journal_path = dir.join(ACTIVATION_JOURNAL_PATH);
    let mut content = fs::read_to_string(&journal_path).unwrap();
    let prepared_hash = snap(2).hash();
    content.push_str(&format!(
        "{{\"schema\":\"eghil.activation-journal/1\",\"event\":\"prepared\",\"epoch\":1,\"generation\":2,\"hash\":\"{}\"}}\n",
        prepared_hash.as_hex()
    ));
    fs::write(&journal_path, content).unwrap();

    let rebooted = Activator::boot(&dir, Arc::new(snap(1)), ControlEpoch::FIRST, "proc-reboot")
        .expect("prepared record does not block boot at gen 1");
    assert_eq!(rebooted.generation(), Generation::FIRST);
}

#[test]
fn fault_15b_prepared_before_convergence_is_a_corrupt_journal() {
    // The guard that makes fault_15 legal-looking: a `prepared` line appended to
    // a cold boot that never converged is impossible history, and boot must
    // refuse it rather than replay it.
    let dir = scratch_dir("f15b");
    let act = boot_at(&dir, 1, ControlEpoch::FIRST);
    drop(act);
    let journal_path = dir.join(ACTIVATION_JOURNAL_PATH);
    let mut content = fs::read_to_string(&journal_path).unwrap();
    let prepared_hash = snap(2).hash();
    content.push_str(&format!(
        "{{\"schema\":\"eghil.activation-journal/1\",\"event\":\"prepared\",\"epoch\":1,\"generation\":2,\"hash\":\"{}\"}}\n",
        prepared_hash.as_hex()
    ));
    fs::write(&journal_path, content).unwrap();

    let error = Activator::boot(&dir, Arc::new(snap(1)), ControlEpoch::FIRST, "proc-reboot")
        .expect_err("prepared before convergence is corrupt history");
    assert!(matches!(
        error,
        ActivationError::Journal(JournalError::Corrupt { .. })
    ));
}

#[test]
fn fault_16_pinned_reader_survives_retirement_ceiling_and_drain_pruning() {
    let dir = scratch_dir("f16");
    let mut act = boot_at(&dir, 1, ControlEpoch::FIRST);
    let boot_token = act.readiness_token().expect("boot readiness token");
    act.mark_converged(&boot_token).expect("boot ready");
    let pin1 = act.pin();
    for g in 2..=12 {
        act.activate(&std_candidate(g, ControlEpoch::FIRST))
            .unwrap();
        let readiness = act.readiness_token().expect("generation readiness token");
        act.mark_converged(&readiness).expect("generation ready");
    }
    act.cell().prune_drained(Duration::ZERO);
    assert!(act.retained().is_empty());
    assert_eq!(pin1.generation, Generation::FIRST);
    assert_eq!(act.generation(), Generation::new(12));
    drop(pin1);
}

#[test]
fn rollout_property_convergence_requires_explicit_acknowledgement() {
    let dir = scratch_dir("rollout-prop");
    let mut act = boot_at(&dir, 1, ControlEpoch::FIRST);
    assert_eq!(act.state(), RolloutState::Activating);
    let boot_token = act.readiness_token().unwrap();
    act.mark_converged(&boot_token).unwrap();
    act.activate(&std_candidate(2, ControlEpoch::FIRST))
        .unwrap();
    assert_eq!(act.state(), RolloutState::Activating);
    assert!(act.status().desired_is_active());
    let readiness = act.readiness_token().unwrap();
    act.mark_converged(&readiness).unwrap();
    assert_eq!(act.state(), RolloutState::Converged);

    // Module map ordering invariance in RolloutStatus digests
    let mut left = BTreeMap::new();
    left.insert("a".to_string(), "1".repeat(64));
    left.insert("b".to_string(), "2".repeat(64));
    let mut right = BTreeMap::new();
    right.insert("b".to_string(), "2".repeat(64));
    right.insert("a".to_string(), "1".repeat(64));
    let s1 = RuntimeSnapshot::new(
        Generation::new(3),
        snap(3).routes,
        snap(3).config,
        FeatureRevision(3),
        AuthorizationRevision(3),
        ModulePins::new(left),
    );
    let s2 = RuntimeSnapshot::new(
        Generation::new(3),
        snap(3).routes,
        snap(3).config,
        FeatureRevision(3),
        AuthorizationRevision(3),
        ModulePins::new(right),
    );
    assert_eq!(s1.hash(), s2.hash());
}
