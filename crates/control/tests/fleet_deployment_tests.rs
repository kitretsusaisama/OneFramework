//! Conformance and adversarial tests for fleet deployment orchestration and runtime promotion (P10.3, P10.8).

use control::deployment::{
    DeploymentApproval, DeploymentError, DeploymentExecutor, DeploymentId, DeploymentPlan,
    DeploymentState, DeploymentStrategy, InMemoryDeploymentExecutor,
};
use control::fleet::{FleetGenerationCoordinator, FleetGenerationError};
use control::regions::command::RegionEpoch;
use control::rollout::{CanaryMetrics, CanaryThresholds};
use kernel::digest::ContentDigest;
use kernel::identity::{ApplicationId, EnvironmentId, GenerationId, PrincipalId, RegionId};
use time::OffsetDateTime;

#[tokio::test]
async fn test_deployment_plan_digest_and_approval_binding() {
    let executor = InMemoryDeploymentExecutor::new();
    let now = OffsetDateTime::now_utc();

    let deployment_id = DeploymentId::new();
    let app_id = ApplicationId::new();
    let env_id = EnvironmentId::new();
    let target_gen = GenerationId::new();
    let artifact_digest = ContentDigest::of_bytes(b"target-binary-v1.0.0");

    let strategy = DeploymentStrategy::Canary {
        initial_percentage: 10,
        step_percentage: 20,
        thresholds: CanaryThresholds::default(),
    };

    let plan = DeploymentPlan::new(
        deployment_id,
        app_id,
        env_id,
        target_gen,
        artifact_digest,
        strategy,
        PrincipalId::new(),
        now,
    );

    let prev_gen = GenerationId::new();
    executor
        .create_deployment(plan.clone(), Some(prev_gen))
        .await
        .unwrap();

    // Validate plan
    executor.validate_plan(&deployment_id).await.unwrap();
    let record = executor.get_deployment(&deployment_id).await.unwrap();
    assert_eq!(record.state, DeploymentState::Validated);

    // Approval with a mismatched plan digest must fail closed
    let rogue_digest = ContentDigest::of_bytes(b"tampered-plan");
    let approver = PrincipalId::new();
    let bad_approval = DeploymentApproval::new(deployment_id, rogue_digest, approver, 3600, now);

    let err = executor.approve_deployment(bad_approval).await.unwrap_err();
    assert!(matches!(
        err,
        DeploymentError::ApprovalDigestMismatch { .. }
    ));

    // Valid approval matching plan digest succeeds
    let good_approval =
        DeploymentApproval::new(deployment_id, plan.plan_digest, approver, 3600, now);
    executor.approve_deployment(good_approval).await.unwrap();

    let approved_record = executor.get_deployment(&deployment_id).await.unwrap();
    assert!(matches!(
        approved_record.state,
        DeploymentState::Approved { .. }
    ));
}

#[tokio::test]
async fn test_self_approval_is_refused() {
    let executor = InMemoryDeploymentExecutor::new();
    let now = OffsetDateTime::now_utc();

    let deployment_id = DeploymentId::new();
    let requester = PrincipalId::new();
    let plan = DeploymentPlan::new(
        deployment_id,
        ApplicationId::new(),
        EnvironmentId::new(),
        GenerationId::new(),
        ContentDigest::of_bytes(b"self-approve-bin"),
        DeploymentStrategy::default(),
        requester,
        now,
    );

    executor
        .create_deployment(plan.clone(), None)
        .await
        .unwrap();
    executor.validate_plan(&deployment_id).await.unwrap();

    // L18 §12.3 separation of duties: the requester cannot approve their own
    // deployment, even with a perfectly matching, unexpired digest.
    let self_approval =
        DeploymentApproval::new(deployment_id, plan.plan_digest, requester, 3600, now);
    let err = executor
        .approve_deployment(self_approval)
        .await
        .unwrap_err();
    assert!(
        matches!(err, DeploymentError::SelfApproval { .. }),
        "{err:?}"
    );

    // An independent approver still succeeds.
    let independent = DeploymentApproval::new(
        deployment_id,
        plan.plan_digest,
        PrincipalId::new(),
        3600,
        now,
    );
    executor.approve_deployment(independent).await.unwrap();
}

#[tokio::test]
async fn test_expired_approval_refusal() {
    let executor = InMemoryDeploymentExecutor::new();
    let now = OffsetDateTime::now_utc();

    let deployment_id = DeploymentId::new();
    let plan = DeploymentPlan::new(
        deployment_id,
        ApplicationId::new(),
        EnvironmentId::new(),
        GenerationId::new(),
        ContentDigest::of_bytes(b"bin"),
        DeploymentStrategy::default(),
        PrincipalId::new(),
        now,
    );

    executor
        .create_deployment(plan.clone(), None)
        .await
        .unwrap();
    executor.validate_plan(&deployment_id).await.unwrap();

    // Expired approval (TTL = -60s)
    let mut expired_approval = DeploymentApproval::new(
        deployment_id,
        plan.plan_digest,
        PrincipalId::new(),
        -60,
        now,
    );
    expired_approval.expires_at = now - time::Duration::seconds(60);

    let err = executor
        .approve_deployment(expired_approval)
        .await
        .unwrap_err();
    assert!(matches!(err, DeploymentError::ApprovalExpired { .. }));
}

#[tokio::test]
async fn test_canary_deployment_progression_and_health_gates() {
    let executor = InMemoryDeploymentExecutor::new();
    let now = OffsetDateTime::now_utc();

    let deployment_id = DeploymentId::new();
    let plan = DeploymentPlan::new(
        deployment_id,
        ApplicationId::new(),
        EnvironmentId::new(),
        GenerationId::new(),
        ContentDigest::of_bytes(b"canary-bin"),
        DeploymentStrategy::Canary {
            initial_percentage: 10,
            step_percentage: 30,
            thresholds: CanaryThresholds {
                max_error_rate: 0.02,
                max_p99_latency_ms: 300,
            },
        },
        PrincipalId::new(),
        now,
    );

    let prev_gen = GenerationId::new();
    executor
        .create_deployment(plan.clone(), Some(prev_gen))
        .await
        .unwrap();
    executor.validate_plan(&deployment_id).await.unwrap();

    let approval = DeploymentApproval::new(
        deployment_id,
        plan.plan_digest,
        PrincipalId::new(),
        3600,
        now,
    );
    executor.approve_deployment(approval).await.unwrap();

    // Start deployment: traffic starts at 10%
    executor.start_deployment(&deployment_id).await.unwrap();
    let record = executor.get_deployment(&deployment_id).await.unwrap();
    assert_eq!(record.traffic_percentage, 10);

    // Canary health gate evaluation: healthy metrics
    let healthy_metrics = CanaryMetrics {
        total_requests: 1000,
        failed_requests: 5,  // 0.5% error rate (< 2%)
        p99_latency_ms: 120, // < 300ms
    };

    let is_healthy = executor
        .evaluate_health_gate(&deployment_id, &healthy_metrics)
        .await
        .unwrap();
    assert!(is_healthy);

    // Advance traffic to 50%
    executor.advance_traffic(&deployment_id, 50).await.unwrap();
    let record50 = executor.get_deployment(&deployment_id).await.unwrap();
    assert_eq!(record50.traffic_percentage, 50);

    // Complete deployment: traffic at 100%
    executor.complete_deployment(&deployment_id).await.unwrap();
    let completed = executor.get_deployment(&deployment_id).await.unwrap();
    assert_eq!(completed.traffic_percentage, 100);
    assert!(matches!(completed.state, DeploymentState::Succeeded { .. }));
}

#[tokio::test]
async fn test_canary_violation_triggers_automated_rollback() {
    let executor = InMemoryDeploymentExecutor::new();
    let now = OffsetDateTime::now_utc();

    let deployment_id = DeploymentId::new();
    let plan = DeploymentPlan::new(
        deployment_id,
        ApplicationId::new(),
        EnvironmentId::new(),
        GenerationId::new(),
        ContentDigest::of_bytes(b"canary-fail"),
        DeploymentStrategy::Canary {
            initial_percentage: 15,
            step_percentage: 25,
            thresholds: CanaryThresholds {
                max_error_rate: 0.01,
                max_p99_latency_ms: 200,
            },
        },
        PrincipalId::new(),
        now,
    );

    let prev_gen = GenerationId::new();
    executor
        .create_deployment(plan.clone(), Some(prev_gen))
        .await
        .unwrap();
    executor.validate_plan(&deployment_id).await.unwrap();

    let approval = DeploymentApproval::new(
        deployment_id,
        plan.plan_digest,
        PrincipalId::new(),
        3600,
        now,
    );
    executor.approve_deployment(approval).await.unwrap();
    executor.start_deployment(&deployment_id).await.unwrap();

    // Unhealthy metrics: 8% error rate (threshold is 1%)
    let spike_metrics = CanaryMetrics {
        total_requests: 1000,
        failed_requests: 80,
        p99_latency_ms: 450,
    };

    let err = executor
        .evaluate_health_gate(&deployment_id, &spike_metrics)
        .await
        .unwrap_err();
    assert!(matches!(err, DeploymentError::HealthGateFailed { .. }));

    let record = executor.get_deployment(&deployment_id).await.unwrap();
    assert!(matches!(
        record.state,
        DeploymentState::RollbackRequired { .. }
    ));

    // Execute rollback
    executor
        .rollback(&deployment_id, "Canary health gate breach".into())
        .await
        .unwrap();
    let rolled_back = executor.get_deployment(&deployment_id).await.unwrap();
    assert_eq!(rolled_back.traffic_percentage, 0);
    assert_eq!(
        rolled_back.state,
        DeploymentState::RolledBack {
            previous_generation: prev_gen,
            at: rolled_back.updated_at,
        }
    );
}

#[tokio::test]
async fn test_fleet_generation_monotonic_sequence_and_lease_drain() {
    let coordinator = FleetGenerationCoordinator::new();
    let env_id = EnvironmentId::new();
    let region = RegionId::new("us-east-1").unwrap();
    let gen1 = GenerationId::new();

    // Register environment with generation sequence 1
    coordinator
        .register_environment(env_id, region, gen1, 1, RegionEpoch::initial())
        .unwrap();

    // Proposing candidate generation sequence 1 (not ahead of 1) must be refused
    let err_stale = coordinator
        .propose_candidate(&env_id, GenerationId::new(), 1)
        .unwrap_err();
    assert_eq!(
        err_stale,
        FleetGenerationError::StaleGenerationPromotion {
            candidate_seq: 1,
            active_seq: 1,
        }
    );

    // Proposing candidate generation sequence 2 succeeds
    let gen2 = GenerationId::new();
    coordinator.propose_candidate(&env_id, gen2, 2).unwrap();

    // In-flight leases can be tracked
    coordinator.update_lease_count(&env_id, 42).unwrap();

    // Promote candidate generation to active
    let promoted = coordinator.promote_active(&env_id).unwrap();
    assert_eq!(promoted, gen2);
}
