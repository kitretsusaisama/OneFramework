//! Integration Tests for Action-Digest Locked Dual-Control Approvals (P13.5, P13-APPROVAL-001, P13-APPROVAL-002).

use kernel::identity::{PrincipalId, TenantId};
use platform_services::governance::{DualControlEngine, GovernanceError, ProposalState};
use std::time::Duration;

#[tokio::test]
async fn test_dual_control_digest_binding_and_self_approval_prevention() {
    let engine = DualControlEngine::new();
    let tenant = TenantId::new();
    let proposer = PrincipalId::new();
    let approver = PrincipalId::new();

    let raw_payload = b"action:execute_database_migration_v2";

    // 1. Create proposal requiring 1 independent approval
    let proposal_id = engine
        .propose(
            tenant,
            proposer,
            "system:migration",
            raw_payload,
            1,
            Duration::from_secs(3600),
        )
        .await
        .expect("Proposal created");

    // 2. Proposer attempts to approve their own proposal -> strictly denied fail-closed!
    let err_self = engine
        .approve(proposal_id, proposer, "token-1")
        .await
        .unwrap_err();
    assert_eq!(err_self, GovernanceError::SelfApprovalDenied);

    // 3. Independent approver approves -> succeeds
    engine
        .approve(proposal_id, approver, "token-2")
        .await
        .expect("Independent approval should succeed");

    let proposal = engine.get_proposal(proposal_id).await.unwrap();
    assert_eq!(proposal.state, ProposalState::Approved);

    // 4. Execution with altered action payload -> strictly denied due to payload mismatch!
    let tampered_payload = b"action:execute_database_DROP_TABLES";
    let err_mismatch = engine
        .execute(proposal_id, approver, tampered_payload, || Ok("success"))
        .await
        .unwrap_err();
    assert!(matches!(
        err_mismatch,
        GovernanceError::PayloadMismatch { .. }
    ));

    // 5. Execution with authentic original payload -> succeeds
    let receipt = engine
        .execute(proposal_id, approver, raw_payload, || Ok("executed_ok"))
        .await
        .expect("Execution should succeed with authentic payload");
    assert_eq!(receipt, "executed_ok");
}

#[tokio::test]
async fn test_expired_approval_rejection() {
    let engine = DualControlEngine::new();
    let tenant = TenantId::new();
    let proposer = PrincipalId::new();
    let approver = PrincipalId::new();

    let payload = b"critical:operation";

    // 0-second TTL to simulate instant expiry
    let proposal_id = engine
        .propose(
            tenant,
            proposer,
            "critical:operation",
            payload,
            1,
            Duration::from_millis(0),
        )
        .await
        .unwrap();

    // Sleep briefly to ensure expiry
    tokio::time::sleep(Duration::from_millis(10)).await;

    let err = engine
        .approve(proposal_id, approver, "token-exp")
        .await
        .unwrap_err();
    assert_eq!(err, GovernanceError::ProposalExpired(proposal_id));
}
