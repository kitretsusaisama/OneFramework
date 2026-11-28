//! Tests for Attenuating Delegation Grants and Agent Identity (P13.3, P13-AGENT-001).

use kernel::agent::{AgentIdentity, DelegationError, DelegationGrant};
use kernel::identity::{PrincipalId, TenantId};

#[test]
fn test_root_grant_authorization() {
    let principal = PrincipalId::new();
    let agent = AgentIdentity::new();
    let tenant = TenantId::new();

    let grant = DelegationGrant::root(
        "grant-root-001",
        principal,
        agent,
        tenant,
        vec!["tools:read".to_string(), "tools:query".to_string()],
        vec!["query_database".to_string(), "read_document".to_string()],
        2,
        "2099-11-18T12:00:00Z",
    );

    assert_eq!(grant.current_depth, 0);
    assert!(grant.authorizes_capability("tools:read").is_ok());
    assert!(grant.authorizes_tool("query_database").is_ok());

    // Undeclared capability fails
    assert!(matches!(
        grant.authorizes_capability("tools:admin"),
        Err(DelegationError::AuthorityEscalationAttempt { .. })
    ));
}

#[test]
fn test_attenuating_child_grant_success() {
    let principal = PrincipalId::new();
    let agent1 = AgentIdentity::new();
    let agent2 = AgentIdentity::new();
    let tenant = TenantId::new();

    let parent_grant = DelegationGrant::root(
        "grant-parent",
        principal,
        agent1,
        tenant,
        vec![
            "compute:run".to_string(),
            "storage:read".to_string(),
            "storage:write".to_string(),
        ],
        vec![
            "tool_a".to_string(),
            "tool_b".to_string(),
            "tool_c".to_string(),
        ],
        2,
        "2099-11-18T12:00:00Z",
    );

    // Child requests strict subset
    let child_grant = parent_grant
        .create_child_grant(
            "grant-child",
            agent2,
            vec!["storage:read".to_string()],
            vec!["tool_a".to_string()],
            "2099-11-18T12:00:00Z",
        )
        .expect("Child grant creation should succeed");

    assert_eq!(child_grant.current_depth, 1);
    assert_eq!(child_grant.parent_grant_id.as_deref(), Some("grant-parent"));
    assert!(child_grant.authorizes_capability("storage:read").is_ok());
    assert!(child_grant.authorizes_tool("tool_a").is_ok());

    // Child does not have parent's other capabilities
    assert!(child_grant.authorizes_capability("storage:write").is_err());
}

#[test]
fn test_child_grant_authority_escalation_attempt_fails_closed() {
    let principal = PrincipalId::new();
    let agent1 = AgentIdentity::new();
    let agent2 = AgentIdentity::new();
    let tenant = TenantId::new();

    let parent_grant = DelegationGrant::root(
        "grant-parent",
        principal,
        agent1,
        tenant,
        vec!["storage:read".to_string()],
        vec!["tool_a".to_string()],
        3,
        "2099-11-18T12:00:00Z",
    );

    // Child requests privilege escalation: "storage:delete" not in parent!
    let err = parent_grant
        .create_child_grant(
            "grant-escalate",
            agent2,
            vec!["storage:read".to_string(), "storage:delete".to_string()],
            vec!["tool_a".to_string()],
            "2099-11-18T12:00:00Z",
        )
        .unwrap_err();

    match err {
        DelegationError::AuthorityEscalationAttempt { requested, .. } => {
            assert_eq!(requested, "storage:delete");
        }
        other => panic!("Expected AuthorityEscalationAttempt, got {:?}", other),
    }
}

#[test]
fn test_max_delegation_depth_exceeded_rejection() {
    let principal = PrincipalId::new();
    let agent = AgentIdentity::new();
    let tenant = TenantId::new();

    // Max depth = 1
    let parent = DelegationGrant::root(
        "grant-root",
        principal,
        agent,
        tenant,
        vec!["read".to_string()],
        vec!["tool1".to_string()],
        1,
        "2099-11-18T12:00:00Z",
    );

    let child1 = parent
        .create_child_grant(
            "grant-child1",
            AgentIdentity::new(),
            vec!["read".to_string()],
            vec!["tool1".to_string()],
            "2099-11-18T12:00:00Z",
        )
        .expect("Depth 1 ok");

    // Depth 2 exceeds max depth 1!
    let err = child1
        .create_child_grant(
            "grant-child2",
            AgentIdentity::new(),
            vec!["read".to_string()],
            vec!["tool1".to_string()],
            "2099-11-18T12:00:00Z",
        )
        .unwrap_err();

    assert!(matches!(
        err,
        DelegationError::DepthExceeded {
            max: 1,
            attempted: 2
        }
    ));
}

#[test]
fn test_revoked_grant_rejection_fail_closed() {
    let principal = PrincipalId::new();
    let agent = AgentIdentity::new();
    let tenant = TenantId::new();

    let mut grant = DelegationGrant::root(
        "grant-root",
        principal,
        agent,
        tenant,
        vec!["read".to_string()],
        vec!["tool1".to_string()],
        2,
        "2099-11-18T12:00:00Z",
    );

    // Revoke
    grant.revoke();

    // Tool check fails
    assert!(matches!(
        grant.authorizes_tool("tool1"),
        Err(DelegationError::GrantRevoked(_))
    ));

    // Child creation fails
    assert!(matches!(
        grant.create_child_grant(
            "child",
            AgentIdentity::new(),
            vec!["read".to_string()],
            vec!["tool1".to_string()],
            "2099-11-18T12:00:00Z"
        ),
        Err(DelegationError::GrantRevoked(_))
    ));
}

#[test]
fn expired_or_malformed_grants_never_authorize() {
    let principal = PrincipalId::new();
    let agent = AgentIdentity::new();
    let tenant = TenantId::new();
    let expired = DelegationGrant::root(
        "expired",
        principal,
        agent,
        tenant,
        vec!["read".into()],
        vec!["read_tool".into()],
        1,
        "2000-01-01T00:00:00Z",
    );
    assert!(matches!(
        expired.authorizes_tool("read_tool"),
        Err(DelegationError::GrantExpired(..))
    ));

    let malformed = DelegationGrant::root(
        "malformed",
        principal,
        agent,
        tenant,
        vec!["read".into()],
        vec!["read_tool".into()],
        1,
        "not-a-timestamp",
    );
    assert!(matches!(
        malformed.authorizes_capability("read"),
        Err(DelegationError::InvalidExpiry(_))
    ));
}

#[test]
fn child_expiry_must_not_outlive_parent() {
    let parent = DelegationGrant::root(
        "parent",
        PrincipalId::new(),
        AgentIdentity::new(),
        TenantId::new(),
        vec!["read".into()],
        vec!["read_tool".into()],
        2,
        "2099-01-01T00:00:00Z",
    );
    let result = parent.create_child_grant(
        "child",
        AgentIdentity::new(),
        vec!["read".into()],
        vec!["read_tool".into()],
        "2099-02-01T00:00:00Z",
    );
    assert!(matches!(
        result,
        Err(DelegationError::ChildExpiryExceedsParent(_))
    ));
}
