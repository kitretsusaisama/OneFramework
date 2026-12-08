//! KELSON Phase 10: Independent Enterprise Platform Conformance Certification (P10.17).
//!
//! Validates the entire end-to-end operational lifecycle conducted by an external
//! enterprise organization operating the Kelson platform independently:
//! 1. Organization & Application Fleet Lifecycle
//! 2. Multi-Region Control Plane Monotonic Coordination
//! 3. Cryptographically Bound Deployment & Canary Rollout
//! 4. Governed Extension Ecosystem, Verification & Emergency Revocation
//! 5. Safety-Bounded Automated Remediation with Dual-Control Enforcement
//! 6. Target Infrastructure Portability Certification

use control::application_registry::{
    ApplicationRegistryService, EnvironmentType, InMemoryApplicationRegistry,
};
use control::deployment::{
    DeploymentApproval, DeploymentExecutor, DeploymentId, DeploymentPlan, DeploymentState,
    DeploymentStrategy, InMemoryDeploymentExecutor, InfrastructureSpec, TargetPlatform,
};
use control::marketplace::{
    DistributionChannel, ExtensionCapability, ExtensionManifest, ExtensionRevocationList,
    FleetExtensionDistributor, MarketplaceCatalog, MarketplaceError, PublisherId, PublisherRecord,
};
use control::organization::{
    InMemoryOrganizationRepository, OrganizationRole, OrganizationService,
};
use control::regions::{
    CommandPayload, CommandStatus, ControlCommand, ControlCommandId, ControlPlaneError,
    MultiRegionCoordinator, RegionEpoch, RegionalControlPlane,
};
use control::remediation::{
    RemediationAction, RemediationEngine, RemediationError, RemediationSafetyPolicy,
    RemediationSignal,
};
use control::rollout::{CanaryMetrics, CanaryThresholds};
use kernel::digest::ContentDigest;
use kernel::identity::{
    ApplicationId, EnvironmentId, GenerationId, OrganizationId, PrincipalId, RegionId,
};
use std::time::SystemTime;
use time::OffsetDateTime;
use uuid::Uuid;

#[tokio::test]
async fn test_phase10_independent_enterprise_platform_conformance_lifecycle() {
    let now_utc = OffsetDateTime::now_utc();
    let sys_now = SystemTime::now();

    // =========================================================================
    // STAGE 1: Organization & Application Fleet Governance (P10.1, P10.4)
    // =========================================================================
    let org_repo = InMemoryOrganizationRepository::new();
    let org_id = OrganizationId::new();
    let owner_id = PrincipalId::new();

    let org = org_repo
        .create_organization(
            org_id,
            "acme-global".to_string(),
            "Acme Global Logistics".to_string(),
            owner_id,
        )
        .await
        .expect("Organization creation must succeed");
    assert_eq!(org.id, org_id);

    let devops_lead = PrincipalId::new();
    org_repo
        .update_member_role(&org_id, devops_lead, OrganizationRole::Admin)
        .await
        .expect("Adding admin member must succeed");

    // Register Application and Production Environment
    let app_registry = InMemoryApplicationRegistry::new();
    let app_id = ApplicationId::new();

    let app = app_registry
        .register_application(
            app_id,
            org_id,
            "routing-engine".to_string(),
            "Logistics Routing Engine".to_string(),
        )
        .await
        .expect("Application registration must succeed");
    assert_eq!(app.id, app_id);

    let prod_env_id = EnvironmentId::new();
    let prod_env = app_registry
        .add_environment(
            &app_id,
            prod_env_id,
            "prod".to_string(),
            EnvironmentType::Production,
            "Production US/EU Fleet".to_string(),
        )
        .await
        .expect("Environment creation must succeed");
    assert_eq!(prod_env.id, prod_env_id);

    // =========================================================================
    // STAGE 2: Multi-Region Control Plane Monotonic Coordination (P10.2)
    // =========================================================================
    let coordinator = MultiRegionCoordinator::new(30, 500); // 30s timeout, 500ms max lag
    let us_east = RegionId::new("us-east-1").expect("Valid region slug");
    let eu_central = RegionId::new("eu-central-1").expect("Valid region slug");

    coordinator
        .register_region(us_east.clone())
        .await
        .expect("Region us-east-1 register");
    coordinator
        .register_region(eu_central.clone())
        .await
        .expect("Region eu-central-1 register");

    // Coordinated monotonic command dispatch
    let initial_epoch = RegionEpoch::initial();
    let cmd1 = ControlCommand::new(
        ControlCommandId::new(),
        us_east.clone(),
        initial_epoch,
        1, // Monotonic sequence 1
        CommandPayload::PromoteGeneration {
            environment_id: prod_env_id,
            generation_id: GenerationId::new(),
        },
        60,
        now_utc,
    );

    let receipt1 = coordinator
        .submit(cmd1)
        .await
        .expect("Command 1 must succeed");
    assert_eq!(receipt1.status, CommandStatus::Applied);
    assert_eq!(receipt1.applied_sequence, 1);

    // Assert sequence regression refusal (fail-closed)
    let stale_cmd = ControlCommand::new(
        ControlCommandId::new(),
        us_east.clone(),
        initial_epoch,
        1, // Stale sequence 1 reused!
        CommandPayload::PromoteGeneration {
            environment_id: prod_env_id,
            generation_id: GenerationId::new(),
        },
        60,
        now_utc,
    );
    let stale_err = coordinator.submit(stale_cmd).await.unwrap_err();
    assert!(matches!(
        stale_err,
        ControlPlaneError::OutdatedSequence { .. }
    ));

    // =========================================================================
    // STAGE 3: Cryptographically Bound Deployment & Canary Rollout (P10.3, P10.8)
    // =========================================================================
    let executor = InMemoryDeploymentExecutor::new();
    let deployment_id = DeploymentId::new();
    let target_gen = GenerationId::new();
    let artifact_digest = ContentDigest::of_bytes(b"target-binary-v10.1.0");

    let strategy = DeploymentStrategy::Canary {
        initial_percentage: 20,
        step_percentage: 40,
        thresholds: CanaryThresholds {
            max_error_rate: 0.01,
            max_p99_latency_ms: 150,
        },
    };

    // The requester must be independent of the approver (devops_lead).
    let requester = PrincipalId::new();
    let plan = DeploymentPlan::new(
        deployment_id,
        app_id,
        prod_env_id,
        target_gen,
        artifact_digest,
        strategy,
        requester,
        now_utc,
    );

    let prev_gen = GenerationId::new();
    executor
        .create_deployment(plan.clone(), Some(prev_gen))
        .await
        .expect("Deployment plan create");
    executor
        .validate_plan(&deployment_id)
        .await
        .expect("Deployment plan validate");

    // Approval bound to plan digest
    let approval =
        DeploymentApproval::new(deployment_id, plan.plan_digest, devops_lead, 3600, now_utc);
    executor
        .approve_deployment(approval)
        .await
        .expect("Deployment approve");

    // Execution sequence: start -> advance -> complete
    executor
        .start_deployment(&deployment_id)
        .await
        .expect("Start deployment");
    let record_deploying = executor
        .get_deployment(&deployment_id)
        .await
        .expect("Get deployment");
    assert_eq!(record_deploying.traffic_percentage, 20);

    // Evaluate health gate with healthy canary metrics
    let healthy_metrics = CanaryMetrics {
        total_requests: 1000,
        failed_requests: 2,
        p99_latency_ms: 80,
    };
    let gate_pass = executor
        .evaluate_health_gate(&deployment_id, &healthy_metrics)
        .await
        .unwrap();
    assert!(gate_pass);

    executor
        .advance_traffic(&deployment_id, 60)
        .await
        .expect("Advance traffic");
    executor
        .complete_deployment(&deployment_id)
        .await
        .expect("Complete deployment");
    let record_completed = executor
        .get_deployment(&deployment_id)
        .await
        .expect("Get deployment");
    assert_eq!(record_completed.traffic_percentage, 100);
    assert!(matches!(
        record_completed.state,
        DeploymentState::Succeeded { .. }
    ));

    // =========================================================================
    // STAGE 4: Governed Extension Ecosystem, Verification & Revocation (P10.6, P10.7)
    // =========================================================================
    let mut catalog = MarketplaceCatalog::new();
    let publisher_id = PublisherId::new();

    let pub_record = PublisherRecord::new(
        publisher_id,
        "Veritas Security Solutions".to_string(),
        "ed25519_veritas_key".to_string(),
        "secops@veritas.io".to_string(),
        sys_now,
    );
    catalog.register_publisher(pub_record);
    catalog
        .verify_publisher(&publisher_id)
        .expect("Publisher verification must succeed");

    let manifest = ExtensionManifest {
        name: "Veritas Realtime Threat Guard".to_string(),
        description: "Zero-latency in-memory packet inspection".to_string(),
        requested_capabilities: vec![ExtensionCapability::Network],
        supported_abi_versions: vec![1, 2],
        min_kelson_version: "10.0.0".to_string(),
    };

    let wasm_bytes = b"\x00asm\x01\x00\x00\x00_threat_guard_payload".to_vec();

    let release = catalog
        .publish_extension(
            &publisher_id,
            "veritas.threat-guard".to_string(),
            "3.4.0".to_string(),
            &wasm_bytes,
            "sig_veritas_valid_token".to_string(),
            manifest,
            sys_now,
        )
        .expect("Extension publication must succeed");

    let distributor = FleetExtensionDistributor::new(ExtensionRevocationList::new());
    let pkg = distributor
        .prepare_package(
            &release,
            DistributionChannel::Stable,
            wasm_bytes.clone(),
            1, // ABI v1
        )
        .expect("Package distribution preparation must succeed");
    assert!(pkg.verify_integrity().is_ok());

    // Emergency revocation drill: compromise discovered
    catalog
        .revoke_publisher(
            &publisher_id,
            "Signing key leak on public pastebin".to_string(),
            sys_now,
        )
        .expect("Publisher revocation must succeed");

    // Catalog resolution immediately fails closed
    let resolve_err = catalog
        .resolve_release("veritas.threat-guard", "3.4.0")
        .unwrap_err();
    assert!(matches!(
        resolve_err,
        MarketplaceError::ExtensionQuarantined { .. } | MarketplaceError::PublisherRevoked { .. }
    ));

    // =========================================================================
    // STAGE 5: Safety-Bounded Automated Remediation with Dual-Control (P10.12)
    // =========================================================================
    let remediation_policy = RemediationSafetyPolicy {
        max_actions_per_hour: 5,
        cooldown_seconds: 15,
        max_signal_age_seconds: 30,
        require_dual_control_for_destructive: true,
    };

    let mut remediation_engine = RemediationEngine::new(remediation_policy);

    let split_brain_signal = RemediationSignal {
        signal_id: Uuid::now_v7(),
        signal_type: "SplitBrainHeartbeatTimeout".to_string(),
        timestamp: sys_now,
        severity: 5,
        description: "Region eu-central-1 unreachable from consensus quorum".to_string(),
    };

    let isolate_action = RemediationAction::IsolatePartition {
        region_id: eu_central.clone(),
    };

    // Attempting destructive isolation without dual-control token fails closed
    let unapproved_err = remediation_engine
        .execute_remediation(&split_brain_signal, isolate_action.clone(), None, sys_now)
        .unwrap_err();
    assert!(matches!(
        unapproved_err,
        RemediationError::DualControlRequired { .. }
    ));

    // Supplying verified dual-control token executes successfully
    let remediation_rec = remediation_engine
        .execute_remediation(
            &split_brain_signal,
            isolate_action,
            Some("dual_approved_token_sre_lead"),
            sys_now,
        )
        .expect("Authorized destructive remediation must succeed");
    assert!(remediation_rec.approved_by_dual_control);

    // =========================================================================
    // STAGE 6: Target Infrastructure Portability Certification (P10.14)
    // =========================================================================
    let target_spec = InfrastructureSpec {
        platform: TargetPlatform::AwsEcs,
        postgres_version: 16,
        redis_available: true,
        tls_enabled: true,
        available_memory_mb: 16384,
    };
    assert!(
        target_spec.validate().is_ok(),
        "Target infrastructure specification must satisfy all enterprise requirements"
    );
}
