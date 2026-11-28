//! Conformance and adversarial tests for multi-region control plane architecture (P10.2).

use control::regions::{
    CommandPayload, CommandStatus, ControlCommand, ControlCommandId, ControlPlaneError,
    MultiRegionCoordinator, RegionEpoch, RegionStatus, RegionalControlPlane,
};
use kernel::identity::{EnvironmentId, GenerationId, RegionId};
use time::OffsetDateTime;

#[tokio::test]
async fn test_region_registration_and_health_monitoring() {
    let coordinator = MultiRegionCoordinator::new(30, 500); // 30s heartbeat timeout, 500ms max lag
    let region_us = RegionId::new("us-east-1").unwrap();
    let region_eu = RegionId::new("eu-central-1").unwrap();

    let rec_us = coordinator
        .register_region(region_us.clone())
        .await
        .unwrap();
    assert_eq!(rec_us.id, region_us);
    assert_eq!(rec_us.epoch, RegionEpoch::initial());
    assert_eq!(rec_us.status, RegionStatus::Active);

    // Duplicate registration rejected
    let dup = coordinator.register_region(region_us.clone()).await;
    assert_eq!(
        dup,
        Err(ControlPlaneError::RegionAlreadyRegistered(
            region_us.clone()
        ))
    );

    // Register second region
    coordinator
        .register_region(region_eu.clone())
        .await
        .unwrap();

    // Normal heartbeat keeps region active
    coordinator
        .record_heartbeat(&region_us, 50, 4)
        .await
        .unwrap();
    let health_us = coordinator.health(&region_us).await.unwrap();
    assert_eq!(health_us.status, RegionStatus::Active);
    assert_eq!(health_us.active_nodes, 4);

    // High replication lag degrades region status
    coordinator
        .record_heartbeat(&region_eu, 800, 2)
        .await
        .unwrap();
    let health_eu = coordinator.health(&region_eu).await.unwrap();
    assert!(matches!(health_eu.status, RegionStatus::Degraded { .. }));
}

#[tokio::test]
async fn test_monotonic_command_sequencing_and_fencing() {
    let coordinator = MultiRegionCoordinator::new(30, 500);
    let region = RegionId::new("us-west-2").unwrap();
    coordinator.register_region(region.clone()).await.unwrap();

    let now = OffsetDateTime::now_utc();
    let initial_epoch = RegionEpoch::initial();

    // Sequence 1: Valid
    let cmd1 = ControlCommand::new(
        ControlCommandId::new(),
        region.clone(),
        initial_epoch,
        1,
        CommandPayload::PromoteGeneration {
            environment_id: EnvironmentId::new(),
            generation_id: GenerationId::new(),
        },
        60,
        now,
    );

    let receipt1 = coordinator.submit(cmd1).await.unwrap();
    assert_eq!(receipt1.status, CommandStatus::Applied);
    assert_eq!(receipt1.applied_sequence, 1);

    // Out-of-order sequence (Sequence 3 when 2 is expected) must be rejected
    let cmd3 = ControlCommand::new(
        ControlCommandId::new(),
        region.clone(),
        initial_epoch,
        3,
        CommandPayload::DrainNode {
            node_id: "node-01".into(),
            deadline_seconds: 15,
        },
        60,
        now,
    );

    let err_seq = coordinator.submit(cmd3).await.unwrap_err();
    assert_eq!(
        err_seq,
        ControlPlaneError::OutdatedSequence {
            command_seq: 3,
            expected_seq: 2,
        }
    );

    // Sequence 2: Valid
    let cmd2 = ControlCommand::new(
        ControlCommandId::new(),
        region.clone(),
        initial_epoch,
        2,
        CommandPayload::QuarantineExtension {
            extension_id: "ext-vulnerable-1".into(),
            reason: "CVE-2027-001".into(),
        },
        60,
        now,
    );

    let receipt2 = coordinator.submit(cmd2).await.unwrap();
    assert_eq!(receipt2.status, CommandStatus::Applied);
    assert_eq!(receipt2.applied_sequence, 2);
}

#[tokio::test]
async fn test_epoch_advancement_and_stale_leader_fencing() {
    let coordinator = MultiRegionCoordinator::new(30, 500);
    let region = RegionId::new("ap-southeast-1").unwrap();
    coordinator.register_region(region.clone()).await.unwrap();

    let now = OffsetDateTime::now_utc();
    let epoch1 = RegionEpoch::initial();

    // Command in Epoch 1
    let cmd1 = ControlCommand::new(
        ControlCommandId::new(),
        region.clone(),
        epoch1,
        1,
        CommandPayload::Custom {
            action: "reboot".into(),
            payload: "{}".into(),
        },
        60,
        now,
    );
    coordinator.submit(cmd1).await.unwrap();

    // Advance epoch to Epoch 2 (e.g. split-brain recovery or leader cutover)
    let epoch2 = coordinator.advance_epoch(&region).await.unwrap();
    assert_eq!(epoch2.as_u64(), 2);

    // Stale command carrying Epoch 1 must be strictly fenced
    let stale_cmd = ControlCommand::new(
        ControlCommandId::new(),
        region.clone(),
        epoch1,
        1,
        CommandPayload::Custom {
            action: "stale-write".into(),
            payload: "{}".into(),
        },
        60,
        now,
    );

    let err_stale = coordinator.submit(stale_cmd).await.unwrap_err();
    assert_eq!(
        err_stale,
        ControlPlaneError::StaleEpoch {
            command_epoch: 1,
            current_epoch: 2,
        }
    );

    // Command in Epoch 2 sequence 1 must succeed
    let valid_cmd_epoch2 = ControlCommand::new(
        ControlCommandId::new(),
        region.clone(),
        epoch2,
        1,
        CommandPayload::Custom {
            action: "epoch-2-init".into(),
            payload: "{}".into(),
        },
        60,
        now,
    );

    let receipt = coordinator.submit(valid_cmd_epoch2).await.unwrap();
    assert_eq!(receipt.status, CommandStatus::Applied);
    assert_eq!(receipt.applied_sequence, 1);
}

#[tokio::test]
async fn test_command_expiration_refusal() {
    let coordinator = MultiRegionCoordinator::new(30, 500);
    let region = RegionId::new("sa-east-1").unwrap();
    coordinator.register_region(region.clone()).await.unwrap();

    let now = OffsetDateTime::now_utc();
    let cmd_id = ControlCommandId::new();

    // Command that expired 10 seconds ago
    let mut expired_cmd = ControlCommand::new(
        cmd_id,
        region.clone(),
        RegionEpoch::initial(),
        1,
        CommandPayload::DrainNode {
            node_id: "node-expired".into(),
            deadline_seconds: 5,
        },
        -10, // negative TTL
        now,
    );
    expired_cmd.expires_at = now - time::Duration::seconds(10);

    let err = coordinator.submit(expired_cmd).await.unwrap_err();
    assert!(matches!(err, ControlPlaneError::CommandExpired { .. }));
}

#[tokio::test]
async fn test_command_deduplication() {
    let coordinator = MultiRegionCoordinator::new(30, 500);
    let region = RegionId::new("ca-central-1").unwrap();
    coordinator.register_region(region.clone()).await.unwrap();

    let now = OffsetDateTime::now_utc();
    let cmd_id = ControlCommandId::new();

    let cmd = ControlCommand::new(
        cmd_id,
        region.clone(),
        RegionEpoch::initial(),
        1,
        CommandPayload::Custom {
            action: "sync".into(),
            payload: "{}".into(),
        },
        60,
        now,
    );

    // First submission: Applied
    let receipt1 = coordinator.submit(cmd.clone()).await.unwrap();
    assert_eq!(receipt1.status, CommandStatus::Applied);

    // Second submission of the same command ID: Deduplicated
    let receipt2 = coordinator.submit(cmd).await.unwrap();
    assert_eq!(receipt2.status, CommandStatus::Deduplicated);
    assert_eq!(receipt2.command_id, cmd_id);
}

#[tokio::test]
async fn test_partition_fail_closed_and_reconciliation() {
    let coordinator = MultiRegionCoordinator::new(1, 500); // 1-second heartbeat timeout
    let region = RegionId::new("me-south-1").unwrap();
    coordinator.register_region(region.clone()).await.unwrap();

    // Sleep for 1.1s to simulate network partition / lost heartbeat
    tokio::time::sleep(tokio::time::Duration::from_millis(1100)).await;

    let now = OffsetDateTime::now_utc();
    let cmd = ControlCommand::new(
        ControlCommandId::new(),
        region.clone(),
        RegionEpoch::initial(),
        1,
        CommandPayload::DrainNode {
            node_id: "node-part".into(),
            deadline_seconds: 10,
        },
        60,
        now,
    );

    // Must fail closed due to partition
    let err = coordinator.submit(cmd).await.unwrap_err();
    assert_eq!(err, ControlPlaneError::RegionPartitioned(region.clone()));

    // Reconciliation report marks Partitioned
    let report = coordinator.reconcile(&region).await.unwrap();
    assert!(matches!(
        report.status,
        control::regions::ReconciliationStatus::Partitioned
    ));
}
