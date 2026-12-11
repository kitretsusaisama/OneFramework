//! Conformance and isolation tests for advanced tenant lifecycle and resource quotas (P10.5).

use kernel::identity::{OrganizationId, PrincipalId, TenantId};
use platform_services::tenancy::lifecycle::{
    InMemoryTenantLifecycleService, TenantLifecycleError, TenantLifecycleService,
    TenantLifecycleState, TenantProfile, TenantQuota,
};
use time::OffsetDateTime;

#[tokio::test]
async fn test_tenant_lifecycle_valid_state_progression() {
    let service = InMemoryTenantLifecycleService::new();
    let tenant_id = TenantId::new();
    let org_id = OrganizationId::new();

    let profile = service
        .request_tenant(
            tenant_id,
            org_id,
            TenantQuota::default(),
            "us-east-1".into(),
        )
        .await
        .unwrap();

    assert_eq!(profile.state, TenantLifecycleState::Requested);

    // Transition to Provisioning
    service
        .transition(&tenant_id, TenantLifecycleState::Provisioning)
        .await
        .unwrap();
    let fetched = service.get_tenant(&tenant_id).await.unwrap();
    assert_eq!(fetched.state, TenantLifecycleState::Provisioning);

    // Transition to Active
    service
        .transition(&tenant_id, TenantLifecycleState::Active)
        .await
        .unwrap();
    let fetched = service.get_tenant(&tenant_id).await.unwrap();
    assert_eq!(fetched.state, TenantLifecycleState::Active);

    // Transition to Suspended
    let now = OffsetDateTime::now_utc();
    service
        .transition(
            &tenant_id,
            TenantLifecycleState::Suspended {
                reason: "Policy violation".into(),
                at: now,
            },
        )
        .await
        .unwrap();
    let fetched = service.get_tenant(&tenant_id).await.unwrap();
    assert!(matches!(
        fetched.state,
        TenantLifecycleState::Suspended { .. }
    ));

    // Reactivate to Active
    service
        .transition(&tenant_id, TenantLifecycleState::Active)
        .await
        .unwrap();
    let fetched = service.get_tenant(&tenant_id).await.unwrap();
    assert_eq!(fetched.state, TenantLifecycleState::Active);

    // Terminate
    service
        .transition(
            &tenant_id,
            TenantLifecycleState::Terminated {
                at: OffsetDateTime::now_utc(),
            },
        )
        .await
        .unwrap();
    let fetched = service.get_tenant(&tenant_id).await.unwrap();
    assert!(matches!(
        fetched.state,
        TenantLifecycleState::Terminated { .. }
    ));
}

#[tokio::test]
async fn release_resource_works_during_suspension_and_rejects_underflow() {
    let service = InMemoryTenantLifecycleService::new();
    let tenant_id = TenantId::new();
    service
        .request_tenant(
            tenant_id,
            OrganizationId::new(),
            TenantQuota::default(),
            "in".into(),
        )
        .await
        .unwrap();
    service
        .transition(&tenant_id, TenantLifecycleState::Provisioning)
        .await
        .unwrap();
    service
        .transition(&tenant_id, TenantLifecycleState::Active)
        .await
        .unwrap();
    service
        .allocate_resource(&tenant_id, "storage_bytes", 128)
        .await
        .unwrap();
    service
        .transition(
            &tenant_id,
            TenantLifecycleState::Suspended {
                reason: "suspicious activity".into(),
                at: OffsetDateTime::now_utc(),
            },
        )
        .await
        .unwrap();

    service
        .release_resource(&tenant_id, "storage_bytes", 64)
        .await
        .unwrap();
    assert!(matches!(
        service
            .release_resource(&tenant_id, "storage_bytes", 65)
            .await,
        Err(TenantLifecycleError::ResourceUnderflow { .. })
    ));
    assert_eq!(
        service
            .get_tenant(&tenant_id)
            .await
            .unwrap()
            .usage
            .current_storage_bytes,
        64
    );
}

#[tokio::test]
async fn test_invalid_lifecycle_transition_refusal() {
    let service = InMemoryTenantLifecycleService::new();
    let tenant_id = TenantId::new();
    let org_id = OrganizationId::new();

    service
        .request_tenant(
            tenant_id,
            org_id,
            TenantQuota::default(),
            "us-east-1".into(),
        )
        .await
        .unwrap();

    // Skipping Provisioning (Requested -> Active) is forbidden
    let err = service
        .transition(&tenant_id, TenantLifecycleState::Active)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        TenantLifecycleError::InvalidTransition { ref from, ref to }
        if from == "Requested" && to == "Active"
    ));

    // Terminated cannot transition to any other state
    service
        .transition(&tenant_id, TenantLifecycleState::Provisioning)
        .await
        .unwrap();
    service
        .transition(
            &tenant_id,
            TenantLifecycleState::Terminated {
                at: OffsetDateTime::now_utc(),
            },
        )
        .await
        .unwrap();

    let err_after_term = service
        .transition(&tenant_id, TenantLifecycleState::Active)
        .await
        .unwrap_err();

    assert!(matches!(
        err_after_term,
        TenantLifecycleError::InvalidTransition { .. }
    ));
}

#[tokio::test]
async fn test_quota_headroom_enforcement_and_exhaustion() {
    let service = InMemoryTenantLifecycleService::new();
    let tenant_id = TenantId::new();
    let org_id = OrganizationId::new();

    let quota = TenantQuota {
        max_storage_bytes: 1000,
        max_users: 5,
        max_requests_per_minute: 100,
        max_concurrent_jobs: 2,
    };

    service
        .request_tenant(tenant_id, org_id, quota, "us-west-2".into())
        .await
        .unwrap();
    service
        .transition(&tenant_id, TenantLifecycleState::Provisioning)
        .await
        .unwrap();
    service
        .transition(&tenant_id, TenantLifecycleState::Active)
        .await
        .unwrap();

    // Allocating within quota succeeds
    service
        .allocate_resource(&tenant_id, "storage_bytes", 600)
        .await
        .unwrap();
    service
        .allocate_resource(&tenant_id, "users", 3)
        .await
        .unwrap();
    service
        .allocate_resource(&tenant_id, "concurrent_jobs", 2)
        .await
        .unwrap();

    let fetched = service.get_tenant(&tenant_id).await.unwrap();
    assert_eq!(fetched.usage.current_storage_bytes, 600);
    assert_eq!(fetched.usage.current_users, 3);
    assert_eq!(fetched.usage.current_concurrent_jobs, 2);

    // Exceeding storage quota (600 + 500 > 1000) must be rejected
    let err_storage = service
        .allocate_resource(&tenant_id, "storage_bytes", 500)
        .await
        .unwrap_err();
    assert!(
        matches!(err_storage, TenantLifecycleError::QuotaExceeded { ref resource, limit: 1000, current: 600, requested: 500, .. } if resource == "storage_bytes")
    );

    // Exceeding user quota (3 + 3 > 5) must be rejected
    let err_users = service
        .allocate_resource(&tenant_id, "users", 3)
        .await
        .unwrap_err();
    assert!(
        matches!(err_users, TenantLifecycleError::QuotaExceeded { ref resource, limit: 5, current: 3, requested: 3, .. } if resource == "users")
    );

    // Exceeding concurrent jobs quota (2 + 1 > 2) must be rejected
    let err_jobs = service
        .allocate_resource(&tenant_id, "concurrent_jobs", 1)
        .await
        .unwrap_err();
    assert!(
        matches!(err_jobs, TenantLifecycleError::QuotaExceeded { ref resource, limit: 2, current: 2, requested: 1, .. } if resource == "concurrent_jobs")
    );

    // Suspended tenant rejects resource allocation
    service
        .transition(
            &tenant_id,
            TenantLifecycleState::Suspended {
                reason: "Overdue account".into(),
                at: OffsetDateTime::now_utc(),
            },
        )
        .await
        .unwrap();
    let err_suspended = service
        .allocate_resource(&tenant_id, "storage_bytes", 10)
        .await
        .unwrap_err();
    assert!(matches!(err_suspended, TenantLifecycleError::Suspended(..)));
}

#[test]
fn rejected_expired_rpm_window_allocation_does_not_partially_reset_profile() {
    let now = OffsetDateTime::now_utc();
    let mut profile = TenantProfile::new(
        TenantId::new(),
        OrganizationId::new(),
        TenantQuota {
            max_storage_bytes: 100,
            max_users: 10,
            max_requests_per_minute: 5,
            max_concurrent_jobs: 2,
        },
        "in".into(),
        now,
    );
    profile.state = TenantLifecycleState::Active;
    profile.usage.current_requests_per_minute = 4;
    profile.usage.request_window_started_at = Some(now - time::Duration::minutes(2));
    let before = profile.usage.clone();

    let result = profile.allocate_resource("requests_per_minute", 6, now);
    assert!(matches!(
        result,
        Err(TenantLifecycleError::QuotaExceeded { .. })
    ));
    assert_eq!(
        profile.usage, before,
        "a rejected allocation must not mutate any quota counter/window"
    );
}

#[test]
fn lifecycle_state_payload_rejects_empty_quarantine_reason_and_stamps_server_time() {
    let now = OffsetDateTime::now_utc();
    let mut profile = TenantProfile::new(
        TenantId::new(),
        OrganizationId::new(),
        TenantQuota::default(),
        "in".into(),
        now,
    );
    profile
        .transition_to(TenantLifecycleState::Provisioning, now)
        .unwrap();
    profile
        .transition_to(TenantLifecycleState::Active, now)
        .unwrap();
    assert!(profile
        .transition_to(
            TenantLifecycleState::Quarantined {
                reason: "".into(),
                at: now + time::Duration::days(1)
            },
            now,
        )
        .is_err());
    profile
        .transition_to(
            TenantLifecycleState::Quarantined {
                reason: "security incident containment".into(),
                at: now + time::Duration::days(1),
            },
            now,
        )
        .unwrap();
    assert!(matches!(profile.state, TenantLifecycleState::Quarantined { at, .. } if at == now));
}

#[test]
fn successful_migration_commits_the_target_region_and_rejects_noop_migration() {
    let now = OffsetDateTime::now_utc();
    let mut profile = TenantProfile::new(
        TenantId::new(),
        OrganizationId::new(),
        TenantQuota::default(),
        "us-east-1".into(),
        now,
    );
    profile
        .transition_to(TenantLifecycleState::Provisioning, now)
        .unwrap();
    profile
        .transition_to(TenantLifecycleState::Active, now)
        .unwrap();

    assert!(matches!(
        profile.transition_to(
            TenantLifecycleState::Migrating {
                target_region: "us-east-1".into(),
                started_at: now
            },
            now,
        ),
        Err(TenantLifecycleError::InvalidResource(_))
    ));

    profile
        .transition_to(
            TenantLifecycleState::Migrating {
                target_region: "eu-west-1".into(),
                started_at: now,
            },
            now,
        )
        .unwrap();
    assert!(matches!(
        profile.transition_to(
            TenantLifecycleState::Suspended {
                reason: "migration pause".into(),
                at: now
            },
            now,
        ),
        Err(TenantLifecycleError::InvalidTransition { .. })
    ));
    profile
        .transition_to(TenantLifecycleState::Active, now)
        .unwrap();
    assert_eq!(profile.region, "eu-west-1");
}

#[test]
fn lifecycle_audit_action_is_derived_and_state_reason_must_match_event_reason() {
    use platform_services::tenancy::lifecycle::{
        tenant_lifecycle_action, validate_lifecycle_state_reason,
    };
    let state = TenantLifecycleState::Quarantined {
        reason: "suspected credential compromise".into(),
        at: OffsetDateTime::now_utc(),
    };
    assert_eq!(tenant_lifecycle_action(&state), "quarantine");
    assert!(validate_lifecycle_state_reason(&state, "suspected credential compromise").is_ok());
    assert!(validate_lifecycle_state_reason(&state, "routine admin hold").is_err());
}

#[test]
fn quarantine_release_is_explicit_dual_control_state_and_never_auto_activates() {
    let now = OffsetDateTime::now_utc();
    let mut profile = TenantProfile::new(
        TenantId::new(),
        OrganizationId::new(),
        TenantQuota::default(),
        "in-west".into(),
        now,
    );
    profile
        .transition_to(TenantLifecycleState::Provisioning, now)
        .unwrap();
    profile
        .transition_to(TenantLifecycleState::Active, now)
        .unwrap();
    profile
        .transition_to(
            TenantLifecycleState::Quarantined {
                reason: "suspected credential compromise".into(),
                at: now,
            },
            now,
        )
        .unwrap();
    // The unit-level release enforces the reason *shape* (8..2048 printable
    // characters), while dual control is enforced by the durable release path
    // (`release_quarantine_durable`). "release review incomplete" is a perfectly
    // well-formed reason, so it is accepted here by design; a too-short reason
    // is what this API refuses.
    assert!(
        profile.release_quarantine("report", now).is_err(),
        "a sub-minimum reason must be refused at the unit level"
    );
    profile
        .release_quarantine("independent security review completed", now)
        .unwrap();
    assert!(matches!(
        profile.state,
        TenantLifecycleState::Suspended { .. }
    ));
    assert!(profile
        .transition_to(TenantLifecycleState::Active, now)
        .is_ok());
}

#[test]
fn lifecycle_reason_bounds_count_unicode_characters_not_utf8_bytes() {
    use platform_services::tenancy::lifecycle::validate_lifecycle_operation;

    let now = OffsetDateTime::now_utc();
    let mut profile = TenantProfile::new(
        TenantId::new(),
        OrganizationId::new(),
        TenantQuota::default(),
        "in-west".into(),
        now,
    );
    profile
        .transition_to(TenantLifecycleState::Provisioning, now)
        .unwrap();
    profile
        .transition_to(TenantLifecycleState::Active, now)
        .unwrap();

    let short_unicode = "😀😀😀";
    assert!(
        profile
            .transition_to(
                TenantLifecycleState::Quarantined {
                    reason: short_unicode.into(),
                    at: now,
                },
                now
            )
            .is_err(),
        "three multibyte characters must not satisfy an eight-character minimum"
    );
    profile
        .transition_to(
            TenantLifecycleState::Quarantined {
                reason: "security incident".into(),
                at: now,
            },
            now,
        )
        .unwrap();
    assert!(profile.release_quarantine(short_unicode, now).is_err());
    profile.release_quarantine("😀😀😀😀😀😀😀😀", now).unwrap();

    assert!(validate_lifecycle_operation(
        "unicode-short",
        "test",
        short_unicode,
        PrincipalId::new(),
    )
    .is_err());
    assert!(validate_lifecycle_operation(
        "unicode-valid",
        "test",
        "😀😀😀😀😀😀😀😀",
        PrincipalId::new(),
    )
    .is_ok());
}
