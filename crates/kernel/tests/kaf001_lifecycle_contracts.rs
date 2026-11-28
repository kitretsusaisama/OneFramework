//! KAF-001 kernel lifecycle contract tests.
//!
//! Every test asserts an observable behaviour or a refused operation: transition
//! outcomes, ledger errors with their reason, and exactly-once callback counts.
//! Nothing asserts that a type can be constructed.
//!
//! Gates: KAF-001-P6-01..P6-06, P6-07..P6-12 (ledger half), P1-11 / P6-20 (the
//! cannot-publish-Ready-after-cancel invariant, proved at the machine level).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use kernel::cancellation::CancellationToken;
use kernel::error::ErrorCategory;
use kernel::lifecycle::ownership::{OwnerKind, ResourceId, ResourceLedger};
use kernel::lifecycle::state::{AppState, LifecycleState};
use kernel::lifecycle::transition::{validate_app_transition, validate_transition};

const LIVE_APP_STATES: [AppState; 7] = [
    AppState::Created,
    AppState::Configured,
    AppState::Composed,
    AppState::Initializing,
    AppState::Ready,
    AppState::Draining,
    AppState::Stopping,
];

const TERMINAL_APP_STATES: [AppState; 3] =
    [AppState::Stopped, AppState::Failed, AppState::Cancelled];

fn app_owner() -> OwnerKind {
    OwnerKind::Application
}

// ------------------------------------------------------------ P6.1 application machine

#[test]
fn app_state_admits_the_forward_path_and_nothing_else() {
    for pair in AppState::forward_path().windows(2) {
        assert!(
            pair[0].can_transition_to(pair[1]),
            "forward edge {:?} -> {:?} must be permitted",
            pair[0],
            pair[1]
        );
    }
    // Readiness cannot be claimed by skipping composition.
    assert!(!AppState::Composed.can_transition_to(AppState::Ready));
    // Re-configuration after composition requires a new application instance.
    assert!(!AppState::Composed.can_transition_to(AppState::Configured));
    assert!(!AppState::Ready.can_transition_to(AppState::Initializing));
    // Stopped is terminal: no restart in place.
    assert!(!AppState::Stopped.can_transition_to(AppState::Created));
}

#[test]
fn every_invalid_app_transition_reports_a_typed_conflict_naming_both_endpoints() {
    let err = validate_app_transition(AppState::Created, AppState::Ready).unwrap_err();
    assert_eq!(err.category, ErrorCategory::Conflict);
    assert!(
        err.message.contains("Created") && err.message.contains("Ready"),
        "conflict must name both endpoints, got: {}",
        err.message
    );
    assert_eq!(
        validate_app_transition(AppState::Ready, AppState::Composed)
            .unwrap_err()
            .category,
        ErrorCategory::Conflict
    );
    assert!(validate_app_transition(AppState::Created, AppState::Configured).is_ok());
}

#[test]
fn cancellation_is_refused_once_readiness_has_been_published() {
    for state in [
        AppState::Created,
        AppState::Configured,
        AppState::Composed,
        AppState::Initializing,
    ] {
        assert!(
            state.can_transition_to(AppState::Cancelled),
            "{state:?} must be cancellable"
        );
    }
    // After readiness the application is *stopping*, not cancelled: reporting a
    // served application's clean stop as a cancellation would misstate the outcome.
    for state in [AppState::Ready, AppState::Draining, AppState::Stopping] {
        assert!(
            !state.can_transition_to(AppState::Cancelled),
            "{state:?} must not be cancellable"
        );
    }
    for state in TERMINAL_APP_STATES {
        assert!(!state.can_transition_to(AppState::Cancelled));
    }
}

#[test]
fn failure_is_reachable_from_every_live_state_and_from_no_terminal_one() {
    for state in LIVE_APP_STATES {
        assert!(
            state.can_transition_to(AppState::Failed),
            "{state:?} must be able to fail"
        );
    }
    for state in TERMINAL_APP_STATES {
        assert!(!state.can_transition_to(AppState::Failed));
        for target in [
            AppState::Created,
            AppState::Ready,
            AppState::Draining,
            AppState::Stopped,
        ] {
            assert!(
                !state.can_transition_to(target),
                "terminal {state:?} -> {target:?} must be refused"
            );
        }
    }
}

#[test]
fn app_state_predicates_agree_with_the_serving_window() {
    assert!(AppState::Ready.is_serving());
    assert!(!AppState::Initializing.is_serving());
    assert!(
        !AppState::Draining.is_serving(),
        "draining refuses new work by definition"
    );
    assert!(AppState::Draining.is_tearing_down());
    assert!(AppState::Stopping.is_tearing_down());
    assert!(!AppState::Ready.is_tearing_down());
    for state in TERMINAL_APP_STATES {
        assert!(state.is_terminal());
        assert!(!state.is_serving());
        assert!(!state.is_tearing_down());
    }
    assert_eq!(
        AppState::forward_path(),
        [
            AppState::Created,
            AppState::Configured,
            AppState::Composed,
            AppState::Initializing,
            AppState::Ready
        ]
    );
}

#[test]
fn a_cancelled_or_failed_application_is_never_observably_ready() {
    // KAF-001-P1-11 / P6-20 at the machine level: an aborted start is not
    // equal, in any predicate, to a served application.
    for outcome in [AppState::Cancelled, AppState::Failed] {
        assert!(!outcome.is_serving());
        assert!(outcome.is_terminal());
        assert!(!outcome.can_transition_to(AppState::Ready));
    }
}

// ------------------------------------------------------------ P6.1 component machine

#[test]
fn component_machine_keeps_both_inherited_edges_and_gains_the_drain_tail() {
    // Edges only the previously dead kernel machine had.
    assert!(validate_transition(LifecycleState::Initialized, LifecycleState::Active).is_ok());
    assert!(validate_transition(LifecycleState::Active, LifecycleState::Draining).is_ok());
    assert!(validate_transition(LifecycleState::Draining, LifecycleState::Stopped).is_ok());
    // Edges only the live host machine had (degrade / disable).
    assert!(validate_transition(LifecycleState::Active, LifecycleState::Degraded).is_ok());
    assert!(validate_transition(LifecycleState::Degraded, LifecycleState::Active).is_ok());
    assert!(validate_transition(LifecycleState::Active, LifecycleState::Disabled).is_ok());
    assert!(validate_transition(LifecycleState::Degraded, LifecycleState::Disabled).is_ok());
    // The drain tail the live host machine was missing.
    assert!(validate_transition(LifecycleState::Draining, LifecycleState::Stopping).is_ok());
    assert!(validate_transition(LifecycleState::Stopping, LifecycleState::Stopped).is_ok());

    // Refusals.
    assert!(validate_transition(LifecycleState::Discovered, LifecycleState::Active).is_err());
    assert!(validate_transition(LifecycleState::Active, LifecycleState::Initialized).is_err());
    assert_eq!(
        validate_transition(LifecycleState::Disabled, LifecycleState::Active)
            .unwrap_err()
            .category,
        ErrorCategory::Conflict
    );
    // Mid-drain disablement is refused: teardown is already owed to the drain path.
    assert!(validate_transition(LifecycleState::Draining, LifecycleState::Disabled).is_err());

    // Predicates.
    assert!(LifecycleState::Degraded.is_serving());
    assert!(LifecycleState::Disabled.is_terminal());
    assert!(!LifecycleState::Draining.is_terminal());
    assert!(!LifecycleState::Failed.is_live());
}

#[test]
fn component_failure_is_reachable_from_every_live_component_state() {
    let live = [
        LifecycleState::Discovered,
        LifecycleState::Validated,
        LifecycleState::Registered,
        LifecycleState::Initialized,
        LifecycleState::Active,
        LifecycleState::Degraded,
        LifecycleState::Draining,
        LifecycleState::Stopping,
    ];
    for state in live {
        assert!(
            state.can_transition_to(LifecycleState::Failed),
            "{state:?} must be able to fail"
        );
    }
    for terminal in [
        LifecycleState::Stopped,
        LifecycleState::Disabled,
        LifecycleState::Failed,
    ] {
        assert!(!terminal.can_transition_to(LifecycleState::Failed));
        assert!(terminal.is_terminal());
        assert!(
            !terminal.can_transition_to(LifecycleState::Active),
            "terminal {terminal:?} must not resume"
        );
    }
}

// ------------------------------------------------------------ P6.2 resource ledger

#[test]
fn every_acquisition_records_an_owner_and_is_reported_until_released() {
    let mut ledger = ResourceLedger::new();
    let id = ledger
        .acquire(app_owner(), "database.pool", "primary", vec![], true)
        .expect("acquisition");
    let acquired = ledger.get(id).expect("recorded");
    assert_eq!(acquired.owner, app_owner());
    assert_eq!(acquired.kind, "database.pool");
    assert_eq!(acquired.label, "primary");
    assert!(!acquired.released);
    assert_eq!(ledger.outstanding().len(), 1);
    assert_eq!(ledger.outstanding_for_owner(&app_owner()).len(), 1);
    assert_eq!(
        ledger
            .outstanding_for_owner(&OwnerKind::Provider("absent".into()))
            .len(),
        0
    );

    let released = ledger.release(id).expect("release");
    assert!(released.released);
    assert!(ledger.is_released(id));
    assert!(ledger.outstanding().is_empty());
}

#[test]
fn an_unnamed_owner_is_refused_rather_than_recorded_as_unowned() {
    let mut ledger = ResourceLedger::new();
    let err = ledger
        .acquire(
            OwnerKind::Provider(String::new()),
            "cache",
            "x",
            vec![],
            true,
        )
        .unwrap_err();
    assert_eq!(err.category, ErrorCategory::Validation);
    assert!(err.message.contains("owner name is empty"));
    assert_eq!(
        ledger.len(),
        0,
        "a refused acquisition must not be recorded"
    );
    assert!(ledger.is_empty());
}

#[test]
fn a_dependency_must_exist_and_still_be_held() {
    let mut ledger = ResourceLedger::new();
    let err = ledger
        .acquire(app_owner(), "repo", "r1", vec![ResourceId(999)], true)
        .unwrap_err();
    assert_eq!(err.category, ErrorCategory::NotFound);

    let pool = ledger
        .acquire(app_owner(), "database.pool", "primary", vec![], true)
        .unwrap();
    ledger.release(pool).unwrap();
    let err = ledger
        .acquire(app_owner(), "repo", "r1", vec![pool], true)
        .unwrap_err();
    assert_eq!(err.category, ErrorCategory::Conflict);
    assert!(
        err.message.contains("already released"),
        "got: {}",
        err.message
    );
}

#[test]
fn a_dependency_edge_always_points_backward_so_cycles_are_unrepresentable() {
    // KAF-001-P6-10 rests on this: `acquire` requires the dependency to already
    // exist, so an edge can only point from a higher sequence to a lower one and
    // a cycle cannot be recorded. That is why disposal_order is infallible.
    let mut ledger = ResourceLedger::new();
    let early = ledger
        .acquire(app_owner(), "bus", "early", vec![], true)
        .unwrap();
    // The cycle-forming edge (early depends on something acquired later) is
    // impossible: the later resource does not exist yet.
    let err = ledger
        .acquire(app_owner(), "bus", "late", vec![ResourceId(7)], true)
        .unwrap_err();
    assert_eq!(err.category, ErrorCategory::NotFound);
    assert_eq!(early, ResourceId(0));
    assert_eq!(ledger.disposal_order(), vec![ResourceId(0)]);
}

#[test]
fn double_release_is_refused_and_cites_the_original_release() {
    let mut ledger = ResourceLedger::new();
    let id = ledger
        .acquire(app_owner(), "queue.consumer", "jobs", vec![], true)
        .unwrap();
    let first = ledger.release(id).unwrap();
    let err = ledger.release(id).unwrap_err();
    assert_eq!(err.category, ErrorCategory::Conflict);
    assert!(
        err.message
            .contains(&format!("{}", first.release_sequence.unwrap())),
        "error must cite the original release sequence, got: {}",
        err.message
    );
    assert_eq!(
        ledger.release(id).unwrap_err().category,
        ErrorCategory::Conflict,
        "the refusal must be repeatable, not a one-shot state change"
    );
}

#[test]
fn releasing_a_dependency_while_a_dependent_is_held_is_refused() {
    let mut ledger = ResourceLedger::new();
    let pool = ledger
        .acquire(app_owner(), "database.pool", "primary", vec![], true)
        .unwrap();
    let repo = ledger
        .acquire(
            OwnerKind::Provider("orders".into()),
            "repository",
            "orders.repo",
            vec![pool],
            true,
        )
        .unwrap();

    let err = ledger.release(pool).unwrap_err();
    assert_eq!(err.category, ErrorCategory::Conflict);
    assert!(err.message.contains("outstanding dependents"));
    assert!(
        !ledger.get(pool).unwrap().released,
        "a refused release must leave the resource held"
    );

    ledger.release(repo).unwrap();
    ledger.release(pool).unwrap();
    assert!(ledger.outstanding().is_empty());
}

#[test]
fn disposal_order_disposes_dependents_before_their_dependencies() {
    let mut ledger = ResourceLedger::new();
    let pool = ledger
        .acquire(app_owner(), "database.pool", "primary", vec![], true)
        .unwrap();
    let repo = ledger
        .acquire(
            OwnerKind::Scope("tenant-a".into()),
            "repository",
            "r",
            vec![pool],
            true,
        )
        .unwrap();
    let service = ledger
        .acquire(
            OwnerKind::Provider("billing".into()),
            "service",
            "invoices",
            vec![repo],
            true,
        )
        .unwrap();

    let order = ledger.disposal_order();
    assert_eq!(order.len(), 3);
    // Following the order and releasing in it must always succeed.
    for id in &order {
        ledger
            .release(*id)
            .unwrap_or_else(|e| panic!("disposal_order yielded an invalid sequence: {e}"));
    }
    assert!(ledger.outstanding().is_empty());
    assert_eq!(order[0], service);
    assert_eq!(order[2], pool);
}

#[test]
fn disposal_order_is_deterministic_and_reverse_acquisition_for_independents() {
    let mut a = ResourceLedger::new();
    let mut b = ResourceLedger::new();
    for ledger in [&mut a, &mut b] {
        ledger
            .acquire(app_owner(), "cache", "c1", vec![], true)
            .unwrap();
        ledger
            .acquire(app_owner(), "cache", "c2", vec![], true)
            .unwrap();
        ledger
            .acquire(
                OwnerKind::Task("sweeper".into()),
                "consumer",
                "c3",
                vec![],
                true,
            )
            .unwrap();
    }
    assert_eq!(
        a.disposal_order(),
        b.disposal_order(),
        "identical ledgers must agree exactly"
    );
    let order = a.disposal_order();
    // Independent resources: latest acquisition disposed first.
    assert_eq!(order, vec![ResourceId(2), ResourceId(1), ResourceId(0)]);
    // Repeated calls do not mutate the ledger.
    assert_eq!(a.disposal_order(), order);
    assert_eq!(a.outstanding().len(), 3);
}

#[test]
fn the_leak_report_is_empty_unless_a_terminal_state_still_holds_resources() {
    let mut ledger = ResourceLedger::new();
    let id = ledger
        .acquire(app_owner(), "file.handle", "f", vec![], true)
        .unwrap();
    assert!(
        ledger.leak_report(AppState::Ready).is_clean(),
        "not terminal"
    );
    assert!(ledger.leak_report(AppState::Draining).is_clean());

    let report = ledger.leak_report(AppState::Stopped);
    assert!(!report.is_clean());
    assert_eq!(report.outstanding.len(), 1);
    assert_eq!(report.outstanding[0].kind, "file.handle");
    assert_eq!(report.outstanding[0].label, "f");
    assert_eq!(report.outstanding[0].owner, "application");
    assert!(report.describe().contains("1 leaked resource(s)"));
    assert!(report.describe().contains("file.handle"));
    assert!(
        report.describe().contains("`f`"),
        "the label must survive into the description: {}",
        report.describe()
    );

    ledger.release(id).unwrap();
    assert!(ledger.leak_report(AppState::Stopped).is_clean());
    assert_eq!(
        ledger.leak_report(AppState::Failed).describe(),
        "no leaked resources"
    );
}

// ------------------------------------------------------------ cancellation primitives

#[test]
fn callbacks_run_exactly_once_in_registration_order() {
    let token = CancellationToken::new();
    let log: Arc<Mutex<Vec<usize>>> = Arc::new(Mutex::new(Vec::new()));
    let total = Arc::new(AtomicUsize::new(0));
    for i in 0..5 {
        let log = Arc::clone(&log);
        let total = Arc::clone(&total);
        token.register(move || {
            log.lock().unwrap().push(i);
            total.fetch_add(1, Ordering::SeqCst);
        });
    }
    assert_eq!(token.pending_callbacks(), 5);
    token.cancel();
    assert_eq!(*log.lock().unwrap(), vec![0, 1, 2, 3, 4]);
    assert_eq!(total.load(Ordering::SeqCst), 5);

    // Second cancel must re-run nothing at all.
    token.cancel();
    assert_eq!(*log.lock().unwrap(), vec![0, 1, 2, 3, 4]);
    assert_eq!(total.load(Ordering::SeqCst), 5);
    assert_eq!(token.pending_callbacks(), 0);
}

#[test]
fn registering_after_cancellation_runs_inline_and_says_so() {
    let token = CancellationToken::new();
    token.cancel();
    let fired = Arc::new(AtomicUsize::new(0));
    let observer = Arc::clone(&fired);
    let ran_inline = token.register(move || {
        observer.fetch_add(1, Ordering::SeqCst);
    });
    assert!(
        ran_inline,
        "must report that no future notification will come"
    );
    assert_eq!(
        fired.load(Ordering::SeqCst),
        1,
        "the callback must run, not be queued and lost"
    );
    assert_eq!(token.pending_callbacks(), 0);
}

#[test]
fn a_callback_is_never_lost_when_cancellation_races_registration() {
    // Whichever order the two threads resolve in, the callback runs exactly once:
    // either it is queued and cancel() drains it, or cancel() already set the
    // flag and register() runs it inline.
    for _ in 0..64 {
        let token = CancellationToken::new();
        let runs = Arc::new(AtomicUsize::new(0));

        let t1 = token.clone();
        let r1 = Arc::clone(&runs);
        let registrar = std::thread::spawn(move || {
            t1.register(move || {
                r1.fetch_add(1, Ordering::SeqCst);
            });
        });
        let t2 = token.clone();
        t2.cancel();
        registrar.join().unwrap();

        assert_eq!(
            runs.load(Ordering::SeqCst),
            1,
            "exactly one run despite the race"
        );
        assert!(token.is_cancelled());
    }
}

#[test]
fn cancellation_is_monotonic_and_pollable() {
    let token = CancellationToken::new();
    assert!(!token.is_cancelled());
    token.cancel();
    assert!(token.is_cancelled());
    token.cancel();
    assert!(token.is_cancelled());
}

#[test]
fn a_panicking_callback_does_not_strand_the_remaining_callbacks() {
    let token = CancellationToken::new();
    let reached = Arc::new(AtomicUsize::new(0));
    for _ in 0..2 {
        let reached = Arc::clone(&reached);
        token.register(move || {
            reached.fetch_add(1, Ordering::SeqCst);
        });
    }
    let reached_panic = Arc::clone(&reached);
    token.register(move || {
        reached_panic.fetch_add(1, Ordering::SeqCst);
        panic!("callback defect");
    });
    // Registered AFTER the panic site, specifically to prove the rest still run.
    let reached_last = Arc::clone(&reached);
    token.register(move || {
        reached_last.fetch_add(1, Ordering::SeqCst);
    });

    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| token.cancel()));
    assert!(outcome.is_err(), "the panic must still propagate");
    assert_eq!(
        reached.load(Ordering::SeqCst),
        4,
        "all four callbacks must run even though one panicked"
    );
    assert!(
        token.is_cancelled(),
        "cancellation state must be published despite the panic"
    );
    assert_eq!(token.pending_callbacks(), 0, "nothing left stranded");
}

#[test]
fn linking_flows_downward_only() {
    let parent = CancellationToken::new();
    let child = parent.child();
    let other = parent.child();
    assert!(!child.is_cancelled());
    assert_eq!(
        parent.pending_callbacks(),
        2,
        "each child links one callback"
    );

    // Cancelling a child must not cancel the parent or its sibling.
    child.cancel();
    assert!(child.is_cancelled());
    assert!(!parent.is_cancelled(), "a child must not cancel its parent");
    assert!(!other.is_cancelled(), "siblings must not be coupled");

    parent.cancel();
    assert!(parent.is_cancelled());
    assert!(
        other.is_cancelled(),
        "an uncancelled child must follow the parent"
    );
    // The already-cancelled child's link callback still ran exactly once, and
    // its own state is unchanged (monotonic).
    assert!(child.is_cancelled());
}
