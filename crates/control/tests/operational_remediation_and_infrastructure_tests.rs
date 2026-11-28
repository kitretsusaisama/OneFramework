use control::deployment::{InfrastructureError, InfrastructureSpec, TargetPlatform};
use control::remediation::{
    RemediationAction, RemediationEngine, RemediationError, RemediationSafetyPolicy,
    RemediationSignal,
};
use kernel::identity::RegionId;
use std::time::{Duration, SystemTime};
use uuid::Uuid;

#[test]
fn test_stale_signal_remediation_aborted() {
    let now = SystemTime::now();
    let old_timestamp = now - Duration::from_secs(65);

    let signal = RemediationSignal {
        signal_id: Uuid::now_v7(),
        signal_type: "HighLatencySpike".to_string(),
        timestamp: old_timestamp,
        severity: 3,
        description: "P99 latency breached 500ms".to_string(),
    };

    let policy = RemediationSafetyPolicy {
        max_actions_per_hour: 5,
        cooldown_seconds: 60,
        max_signal_age_seconds: 30,
        require_dual_control_for_destructive: true,
    };

    let mut engine = RemediationEngine::new(policy);
    let action = RemediationAction::RestartNode {
        node_id: "node-worker-01".to_string(),
    };

    let err = engine
        .execute_remediation(&signal, action, None, now)
        .unwrap_err();
    assert!(matches!(
        err,
        RemediationError::StaleSignalAborted { .. }
    ));
}

#[test]
fn test_remediation_cooldown_and_rate_limits() {
    let mut now = SystemTime::now();
    let policy = RemediationSafetyPolicy {
        max_actions_per_hour: 2,
        cooldown_seconds: 10,
        max_signal_age_seconds: 60,
        require_dual_control_for_destructive: false,
    };

    let mut engine = RemediationEngine::new(policy);

    let signal1 = RemediationSignal {
        signal_id: Uuid::now_v7(),
        signal_type: "MemoryPressure".to_string(),
        timestamp: now,
        severity: 2,
        description: "Node memory > 85%".to_string(),
    };

    // 1. First action succeeds
    let _rec1 = engine
        .execute_remediation(
            &signal1,
            RemediationAction::RestartNode {
                node_id: "node-1".to_string(),
            },
            None,
            now,
        )
        .unwrap();
    assert_eq!(engine.execution_count(), 1);

    // 2. Immediate second action triggers cooldown error
    let err_cooldown = engine
        .execute_remediation(
            &signal1,
            RemediationAction::RestartNode {
                node_id: "node-2".to_string(),
            },
            None,
            now + Duration::from_secs(2), // only 2s elapsed, cooldown is 10s
        )
        .unwrap_err();
    assert!(matches!(
        err_cooldown,
        RemediationError::CooldownActive { .. }
    ));

    // 3. Advance past cooldown (15s): second action succeeds
    now += Duration::from_secs(15);
    let signal2 = RemediationSignal {
        signal_id: Uuid::now_v7(),
        signal_type: "MemoryPressure".to_string(),
        timestamp: now,
        severity: 2,
        description: "Node memory > 85%".to_string(),
    };

    engine
        .execute_remediation(
            &signal2,
            RemediationAction::RestartNode {
                node_id: "node-2".to_string(),
            },
            None,
            now,
        )
        .unwrap();
    assert_eq!(engine.execution_count(), 2);

    // 4. Advance past cooldown (15s): third action breaches rate limit of 2/hour
    now += Duration::from_secs(15);
    let signal3 = RemediationSignal {
        signal_id: Uuid::now_v7(),
        signal_type: "MemoryPressure".to_string(),
        timestamp: now,
        severity: 2,
        description: "Node memory > 85%".to_string(),
    };

    let err_rate = engine
        .execute_remediation(
            &signal3,
            RemediationAction::RestartNode {
                node_id: "node-3".to_string(),
            },
            None,
            now,
        )
        .unwrap_err();
    assert!(matches!(
        err_rate,
        RemediationError::RateLimitExceeded { .. }
    ));
}

#[test]
fn test_dual_control_for_destructive_remediation() {
    let now = SystemTime::now();
    let policy = RemediationSafetyPolicy {
        max_actions_per_hour: 10,
        cooldown_seconds: 0,
        max_signal_age_seconds: 60,
        require_dual_control_for_destructive: true,
    };

    let mut engine = RemediationEngine::new(policy);
    let signal = RemediationSignal {
        signal_id: Uuid::now_v7(),
        signal_type: "SplitBrainDetected".to_string(),
        timestamp: now,
        severity: 5,
        description: "Region us-west network partition".to_string(),
    };

    let destructive_action = RemediationAction::IsolatePartition {
        region_id: RegionId::new("us-west").unwrap(),
    };

    // 1. Destructive action without approval token fails
    let err = engine
        .execute_remediation(&signal, destructive_action.clone(), None, now)
        .unwrap_err();
    assert!(matches!(
        err,
        RemediationError::DualControlRequired { .. }
    ));

    // 2. Destructive action with valid dual-control token succeeds
    let record = engine
        .execute_remediation(
            &signal,
            destructive_action,
            Some("dual_approved_token_secops_99182"),
            now,
        )
        .unwrap();
    assert!(record.approved_by_dual_control);
}

#[test]
fn test_infrastructure_target_validation() {
    // 1. PostgreSQL 15 rejected
    let invalid_pg = InfrastructureSpec {
        platform: TargetPlatform::Kubernetes,
        postgres_version: 15,
        redis_available: true,
        tls_enabled: true,
        available_memory_mb: 4096,
    };
    let err = invalid_pg.validate().unwrap_err();
    assert!(matches!(
        err,
        InfrastructureError::PostgresVersionUnsupported { .. }
    ));

    // 2. Production Kubernetes without TLS rejected
    let no_tls = InfrastructureSpec {
        platform: TargetPlatform::Kubernetes,
        postgres_version: 16,
        redis_available: true,
        tls_enabled: false,
        available_memory_mb: 4096,
    };
    let err = no_tls.validate().unwrap_err();
    assert!(matches!(err, InfrastructureError::TlsRequired { .. }));

    // 3. Insufficient memory rejected
    let low_mem = InfrastructureSpec {
        platform: TargetPlatform::LocalContainer,
        postgres_version: 16,
        redis_available: false,
        tls_enabled: false,
        available_memory_mb: 512,
    };
    let err = low_mem.validate().unwrap_err();
    assert!(matches!(err, InfrastructureError::InsufficientMemory { .. }));

    // 4. Conforming specification passes
    let valid_spec = InfrastructureSpec {
        platform: TargetPlatform::AwsEcs,
        postgres_version: 16,
        redis_available: true,
        tls_enabled: true,
        available_memory_mb: 8192,
    };
    assert!(valid_spec.validate().is_ok());
}
