//! Integration tests for Monotonic Worker Lease Fencing and Drain Lifecycles (Gate P14-WORKER).

use platform_services::events::{FleetError, WorkerFleetCoordinator, WorkerStatus};

#[test]
fn test_monotonic_fencing_token_and_zombie_worker_rejection() {
    let coordinator = WorkerFleetCoordinator::new();

    coordinator.register_worker("worker-1", 1000);
    coordinator.register_worker("worker-2", 1000);

    // 1. Worker 1 acquires lease on partition-10 for 500ms
    let lease_1 = coordinator
        .acquire_lease("partition-10", "worker-1", 500, 1000)
        .expect("worker-1 lease acquisition succeeds");

    assert_eq!(lease_1.resource_id, "partition-10");
    assert_eq!(lease_1.worker_id, "worker-1");
    let token_1 = lease_1.fencing_token;

    // 2. Time advances beyond lease expiration: now = 2000 (expired at 1500)
    // Worker 2 acquires the expired lease. Fencing token must be strictly greater: F_2 > F_1
    let lease_2 = coordinator
        .acquire_lease("partition-10", "worker-2", 1000, 2000)
        .expect("worker-2 should steal expired lease");

    assert_eq!(lease_2.worker_id, "worker-2");
    let token_2 = lease_2.fencing_token;
    assert!(
        token_2 > token_1,
        "Fencing token must be strictly monotonically increasing: {token_2} > {token_1}"
    );

    // 3. Zombie Worker 1 wakes up from network partition and attempts to commit using token_1
    let err = coordinator
        .verify_and_commit("partition-10", "worker-1", token_1, 2100)
        .expect_err("stale worker commit with superseded token must fail");

    assert_eq!(
        err,
        FleetError::FencingViolation {
            resource_id: "partition-10".to_string(),
            presented_token: token_1,
            current_token: token_2,
        }
    );

    // 4. Valid Worker 2 commits with token_2 -> succeeds!
    assert!(coordinator
        .verify_and_commit("partition-10", "worker-2", token_2, 2200)
        .is_ok());
}

#[test]
fn test_worker_drain_lifecycle() {
    let coordinator = WorkerFleetCoordinator::new();
    coordinator.register_worker("worker-drain-target", 1000);

    // Acquire task to simulate 1 in-flight operation
    let lease = coordinator
        .acquire_lease("job-task-1", "worker-drain-target", 5000, 1000)
        .unwrap();

    // Initiate drain while task is still in-flight
    let status_during_drain = coordinator
        .drain_worker("worker-drain-target")
        .expect("drain initiation succeeds");
    assert_eq!(status_during_drain, WorkerStatus::Draining);

    // Draining worker cannot acquire NEW leases
    let err = coordinator
        .acquire_lease("job-task-2", "worker-drain-target", 5000, 1100)
        .expect_err("draining worker must not accept new work");
    assert!(matches!(err, FleetError::WorkerNotActive(..)));

    // When the in-flight task completes, worker status transitions automatically to Drained
    assert!(coordinator
        .verify_and_commit(
            "job-task-1",
            "worker-drain-target",
            lease.fencing_token,
            1200
        )
        .is_ok());

    assert_eq!(
        coordinator.worker_status("worker-drain-target"),
        Some(WorkerStatus::Drained)
    );
}

#[test]
fn test_expired_lease_rejected() {
    let coordinator = WorkerFleetCoordinator::new();
    coordinator.register_worker("worker-timeout", 1000);

    let lease = coordinator
        .acquire_lease("partition-expired", "worker-timeout", 500, 1000)
        .unwrap();

    // Attempt to commit after expiration without any other worker taking it
    let err = coordinator
        .verify_and_commit(
            "partition-expired",
            "worker-timeout",
            lease.fencing_token,
            2000,
        )
        .expect_err("expired lease commit must fail");

    assert_eq!(
        err,
        FleetError::LeaseExpired("partition-expired".to_string())
    );
}
