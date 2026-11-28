//! Integration Tests for Governed Agent Execution & Durable Checkpointing (P13.3, P13-AGENT-002 to P13-AGENT-004).

use kernel::agent::{AgentIdentity, DelegationError, DelegationGrant, DelegationGrantResolver};
use kernel::identity::{PrincipalId, TenantId};
use std::collections::HashMap;
use std::sync::RwLock;

#[derive(Default)]
struct TestDelegationResolver {
    grants: RwLock<HashMap<(TenantId, String), DelegationGrant>>,
}

impl TestDelegationResolver {
    fn insert(&self, grant: DelegationGrant) {
        self.grants
            .write()
            .unwrap()
            .insert((grant.tenant_id, grant.grant_id.clone()), grant);
    }

    fn revoke(&self, tenant: TenantId, grant_id: &str) {
        self.grants
            .write()
            .unwrap()
            .remove(&(tenant, grant_id.to_string()));
    }
}

impl DelegationGrantResolver for TestDelegationResolver {
    fn resolve_live_grant(
        &self,
        tenant_id: TenantId,
        grant_id: &str,
    ) -> Result<Option<DelegationGrant>, DelegationError> {
        let grant = self
            .grants
            .read()
            .map_err(|error| DelegationError::AuthorityStoreUnavailable(error.to_string()))?
            .get(&(tenant_id, grant_id.to_string()))
            .cloned();
        Ok(grant.filter(|value| value.validate_at(time::OffsetDateTime::now_utc()).is_ok()))
    }
}

use runtime::agent::{
    AgentCheckpoint, AgentExecution, AgentExecutionError, AgentExecutionState, CheckpointError,
};

#[test]
fn tool_step_is_rejected_before_execution_is_running() {
    let principal = PrincipalId::new();
    let agent_id = AgentIdentity::new();
    let tenant_id = TenantId::new();
    let grant = DelegationGrant::root(
        "grant-before-running",
        principal,
        agent_id,
        tenant_id,
        vec!["tools:read".to_string()],
        vec!["read_record".to_string()],
        0,
        "2099-11-18T12:00:00Z",
    );
    let resolver = TestDelegationResolver::default();
    resolver.insert(grant.clone());
    let mut execution =
        AgentExecution::new("exec-before-running", agent_id, tenant_id, grant, 1, 1);

    let error = execution
        .execute_tool_step(&resolver, "read_record", "tools:read")
        .unwrap_err();
    assert!(matches!(
        error,
        AgentExecutionError::InvalidTransition(_, _)
    ));
    assert_eq!(execution.current_step, 0);
    assert_eq!(execution.state, AgentExecutionState::Created);
}

#[test]
fn execution_cannot_complete_before_it_is_running() {
    let agent = AgentIdentity::new();
    let tenant = TenantId::new();
    let grant = DelegationGrant::root(
        "grant-complete-before-running",
        PrincipalId::new(),
        agent,
        tenant,
        vec!["tools:read".into()],
        vec!["read_record".into()],
        0,
        "2099-11-18T12:00:00Z",
    );
    let mut execution =
        AgentExecution::new("exec-complete-before-running", agent, tenant, grant, 1, 1);
    assert!(matches!(
        execution.complete("forged completion"),
        Err(AgentExecutionError::InvalidTransition(_, _))
    ));
    assert_eq!(execution.state, AgentExecutionState::Created);
}

#[test]
fn completion_rejects_unbounded_or_control_character_summary() {
    let agent = AgentIdentity::new();
    let tenant = TenantId::new();
    let grant = DelegationGrant::root(
        "grant-invalid-summary",
        PrincipalId::new(),
        agent,
        tenant,
        vec!["tools:read".into()],
        vec!["read_record".into()],
        0,
        "2099-11-18T12:00:00Z",
    );
    let resolver = TestDelegationResolver::default();
    resolver.insert(grant.clone());
    let mut execution = AgentExecution::new("exec-invalid-summary", agent, tenant, grant, 1, 1);
    execution.authorize(&resolver).unwrap();
    execution.start(&resolver).unwrap();
    assert!(matches!(
        execution.complete("bad\nsummary"),
        Err(AgentExecutionError::InvalidSummary)
    ));
    assert!(matches!(
        execution.complete("x".repeat(4_097)),
        Err(AgentExecutionError::InvalidSummary)
    ));
    assert_eq!(execution.state, AgentExecutionState::Running);
}

#[test]
fn test_agent_successful_lifecycle_and_step_execution() {
    let principal = PrincipalId::new();
    let agent_id = AgentIdentity::new();
    let tenant_id = TenantId::new();

    let grant = DelegationGrant::root(
        "grant-root",
        principal,
        agent_id,
        tenant_id,
        vec!["tools:query".to_string(), "tools:read".to_string()],
        vec!["query_orders".to_string(), "read_inventory".to_string()],
        3,
        "2099-11-18T12:00:00Z",
    );

    let resolver = TestDelegationResolver::default();
    resolver.insert(grant.clone());
    let mut execution = AgentExecution::new("exec-001", agent_id, tenant_id, grant, 10, 100);
    assert_eq!(execution.state, AgentExecutionState::Created);

    // 1. Authorize
    execution
        .authorize(&resolver)
        .expect("Authorization should succeed");
    assert_eq!(execution.state, AgentExecutionState::Authorized);

    // 2. Start
    execution.start(&resolver).expect("Start should succeed");
    assert_eq!(execution.state, AgentExecutionState::Running);

    // 3. Execute authorized tool step 1
    execution
        .execute_tool_step(&resolver, "query_orders", "tools:query")
        .expect("Authorized tool step 1 should succeed");
    assert_eq!(execution.current_step, 1);
    assert_eq!(execution.state, AgentExecutionState::Running);

    // 4. Execute authorized tool step 2
    execution
        .execute_tool_step(&resolver, "read_inventory", "tools:read")
        .expect("Authorized tool step 2 should succeed");
    assert_eq!(execution.current_step, 2);

    // 5. Complete
    execution
        .complete("Analyzed inventory and open orders successfully")
        .expect("Completion should succeed");
    assert!(matches!(
        execution.state,
        AgentExecutionState::Completed { .. }
    ));
}

#[test]
fn test_default_deny_tool_boundary_rejection() {
    let principal = PrincipalId::new();
    let agent_id = AgentIdentity::new();
    let tenant_id = TenantId::new();

    let grant = DelegationGrant::root(
        "grant-root",
        principal,
        agent_id,
        tenant_id,
        vec!["tools:read".to_string()],
        vec!["read_document".to_string()],
        2,
        "2099-11-18T12:00:00Z",
    );

    let resolver = TestDelegationResolver::default();
    resolver.insert(grant.clone());
    let mut execution =
        AgentExecution::new("exec-unauth-tool", agent_id, tenant_id, grant, 10, 100);
    execution.authorize(&resolver).unwrap();
    execution.start(&resolver).unwrap();

    // Attempting to execute undeclared tool "delete_database" fails closed!
    let err = execution
        .execute_tool_step(&resolver, "delete_database", "tools:read")
        .unwrap_err();

    assert!(
        matches!(err, AgentExecutionError::UnauthorizedTool { ref tool, .. } if tool == "delete_database")
    );
    assert!(matches!(
        execution.state,
        AgentExecutionState::Failed { .. }
    ));
}

#[test]
fn test_default_deny_capability_boundary_rejection() {
    let principal = PrincipalId::new();
    let agent_id = AgentIdentity::new();
    let tenant_id = TenantId::new();

    let grant = DelegationGrant::root(
        "grant-root",
        principal,
        agent_id,
        tenant_id,
        vec!["tools:read".to_string()],
        vec!["execute_script".to_string()],
        2,
        "2099-11-18T12:00:00Z",
    );

    let resolver = TestDelegationResolver::default();
    resolver.insert(grant.clone());
    let mut execution = AgentExecution::new("exec-unauth-cap", agent_id, tenant_id, grant, 10, 100);
    execution.authorize(&resolver).unwrap();
    execution.start(&resolver).unwrap();

    // Tool is declared, but requested capability "sys:admin" is unauthorized!
    let err = execution
        .execute_tool_step(&resolver, "execute_script", "sys:admin")
        .unwrap_err();

    assert!(matches!(err, AgentExecutionError::UnauthorizedTool { .. }));
    assert!(matches!(
        execution.state,
        AgentExecutionState::Failed { .. }
    ));
}

#[test]
fn test_revoked_grant_quarantine_fail_closed() {
    let principal = PrincipalId::new();
    let agent_id = AgentIdentity::new();
    let tenant_id = TenantId::new();

    let grant = DelegationGrant::root(
        "grant-root",
        principal,
        agent_id,
        tenant_id,
        vec!["tools:read".to_string()],
        vec!["read_log".to_string()],
        2,
        "2099-11-18T12:00:00Z",
    );

    let resolver = TestDelegationResolver::default();
    resolver.insert(grant.clone());
    let mut execution = AgentExecution::new(
        "exec-quarantine",
        agent_id,
        tenant_id,
        grant.clone(),
        10,
        100,
    );
    execution.authorize(&resolver).unwrap();
    execution.start(&resolver).unwrap();

    // Revoke the authoritative grant midway (other workers observe the same state).
    resolver.revoke(tenant_id, "grant-root");

    // Subsequent tool step execution detects revocation and quarantines agent
    let err = execution
        .execute_tool_step(&resolver, "read_log", "tools:read")
        .unwrap_err();

    assert!(matches!(err, AgentExecutionError::AgentQuarantined(_)));
    assert!(matches!(
        execution.state,
        AgentExecutionState::Quarantined { .. }
    ));
}

#[test]
fn test_max_step_budget_exhaustion() {
    let principal = PrincipalId::new();
    let agent_id = AgentIdentity::new();
    let tenant_id = TenantId::new();

    let grant = DelegationGrant::root(
        "grant-root",
        principal,
        agent_id,
        tenant_id,
        vec!["step:allowed".to_string()],
        vec!["step_tool".to_string()],
        2,
        "2099-11-18T12:00:00Z",
    );

    // Max steps = 2
    let resolver = TestDelegationResolver::default();
    resolver.insert(grant.clone());
    let mut execution = AgentExecution::new("exec-budget", agent_id, tenant_id, grant, 2, 100);
    execution.authorize(&resolver).unwrap();
    execution.start(&resolver).unwrap();

    execution
        .execute_tool_step(&resolver, "step_tool", "step:allowed")
        .unwrap(); // Step 1
    execution
        .execute_tool_step(&resolver, "step_tool", "step:allowed")
        .unwrap(); // Step 2

    // Step 3 exceeds limit of 2!
    let err = execution
        .execute_tool_step(&resolver, "step_tool", "step:allowed")
        .unwrap_err();

    assert!(matches!(
        err,
        AgentExecutionError::MaxStepsExceeded {
            limit: 2,
            current: 3
        }
    ));
    assert!(matches!(
        execution.state,
        AgentExecutionState::Failed { .. }
    ));
}

#[test]
fn test_durable_checkpoint_and_fencing_token_validation() {
    let principal = PrincipalId::new();
    let agent_id = AgentIdentity::new();
    let tenant_id = TenantId::new();

    let grant = DelegationGrant::root(
        "grant-root",
        principal,
        agent_id,
        tenant_id,
        vec!["tools:read".to_string()],
        vec!["tool_a".to_string()],
        2,
        "2099-11-18T12:00:00Z",
    );

    let resolver = TestDelegationResolver::default();
    resolver.insert(grant.clone());
    let mut execution = AgentExecution::new("exec-chk", agent_id, tenant_id, grant, 10, 100);
    execution.authorize(&resolver).unwrap();
    execution.start(&resolver).unwrap();
    execution
        .execute_tool_step(&resolver, "tool_a", "tools:read")
        .unwrap();

    // 1. Capture checkpoint at fencing token 101 (higher than active 100)
    let checkpoint =
        AgentCheckpoint::capture(&execution, 101, 100).expect("Checkpoint should succeed");
    assert_eq!(checkpoint.step_number, 1);
    assert_eq!(checkpoint.fencing_token, 101);
    assert!(checkpoint.verify_digest().is_ok());

    // 2. Stale worker attempting to checkpoint with stale fencing token 95 (< 101) fails closed
    let err = AgentCheckpoint::capture(&execution, 95, 101).unwrap_err();
    assert!(matches!(
        err,
        CheckpointError::StaleFencingToken {
            current: 101,
            attempted: 95
        }
    ));
}

#[test]
fn execution_rejects_delegation_bound_to_another_agent_or_tenant() {
    let principal = PrincipalId::new();
    let grant_agent = AgentIdentity::new();
    let execution_agent = AgentIdentity::new();
    let tenant_id = TenantId::new();
    let grant = DelegationGrant::root(
        "grant-mismatch",
        principal,
        grant_agent,
        tenant_id,
        vec!["tools:read".into()],
        vec!["read_log".into()],
        1,
        "2099-11-18T12:00:00Z",
    );
    let resolver = TestDelegationResolver::default();
    resolver.insert(grant.clone());
    let mut execution =
        AgentExecution::new("exec-mismatch", execution_agent, tenant_id, grant, 10, 1);
    assert!(matches!(
        execution.authorize(&resolver),
        Err(AgentExecutionError::DelegationContextMismatch)
    ));
    assert!(matches!(
        execution.state,
        AgentExecutionState::Quarantined { .. }
    ));
}

#[test]
fn expired_delegation_quarantines_execution_before_tool_side_effect() {
    let principal = PrincipalId::new();
    let agent = AgentIdentity::new();
    let tenant = TenantId::new();
    let grant = DelegationGrant::root(
        "grant-expired",
        principal,
        agent,
        tenant,
        vec!["tools:read".into()],
        vec!["read_log".into()],
        1,
        "2000-01-01T00:00:00Z",
    );
    let resolver = TestDelegationResolver::default();
    resolver.insert(grant.clone());
    let mut execution = AgentExecution::new("exec-expired", agent, tenant, grant, 10, 1);
    assert!(matches!(
        execution.authorize(&resolver),
        Err(AgentExecutionError::AgentQuarantined(_))
    ));
    assert_eq!(execution.current_step, 0);
}
